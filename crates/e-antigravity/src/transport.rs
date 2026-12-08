use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use e_runtime::{agent::MODEL_DISCOVERY_TIMEOUT, RuntimeError, RuntimeErrorKind};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};

use crate::wire::Frame;

pub(crate) const MAX_FRAME: usize = 8 * 1024 * 1024;
const INBOX: usize = 8;
const WRITE_LIMIT: Duration = Duration::from_secs(5);
const CLOSE_LIMIT: Duration = Duration::from_secs(5);
const MAX_MODELS_OUTPUT: u64 = 64 * 1024;

pub(crate) fn error(kind: RuntimeErrorKind, text: impl Into<String>) -> RuntimeError {
    RuntimeError::new(kind, text)
}

pub(crate) fn discover() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let name = format!("agy{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&paths)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(&name))
        .find(|path| path.is_file())
}

pub(crate) async fn list_models(program: &Path, cwd: &Path) -> Result<Vec<u8>, RuntimeError> {
    let mut cmd = Command::new(program);
    cmd.arg("models")
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (mut child, mut tree) = spawn_owned(cmd, "models")?;
    let result = timeout(MODEL_DISCOVERY_TIMEOUT, async {
        let mut output = Vec::new();
        child
            .stdout
            .take()
            .expect("piped stdout")
            .take(MAX_MODELS_OUTPUT + 1)
            .read_to_end(&mut output)
            .await
            .map_err(|_| {
                error(
                    RuntimeErrorKind::Transport,
                    "Could not read agy models output",
                )
            })?;
        if output.len() as u64 > MAX_MODELS_OUTPUT {
            return Err(error(
                RuntimeErrorKind::Transport,
                "agy models exceeded the output limit",
            ));
        }
        let status = child.wait().await.map_err(|_| {
            error(
                RuntimeErrorKind::Transport,
                "Could not read agy models exit status",
            )
        })?;
        if !status.success() {
            return Err(error(
                RuntimeErrorKind::Rejected,
                "agy models failed; check native Antigravity sign-in and CLI support",
            ));
        }
        Ok(output)
    })
    .await
    .unwrap_or_else(|_| {
        Err(error(
            RuntimeErrorKind::Transport,
            "agy models discovery deadline elapsed",
        ))
    });
    close_process(&mut child, &mut tree).await?;
    result
}

fn spawn_owned(mut cmd: Command, subcommand: &str) -> Result<(Child, ProcessTree), RuntimeError> {
    cmd.kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000 | 0x00000004); // CREATE_NO_WINDOW | CREATE_SUSPENDED
    let child = cmd.spawn().map_err(|err| {
        error(
            RuntimeErrorKind::Transport,
            format!("Cannot start agy {subcommand}: {err}. Install and sign in to Antigravity separately."),
        )
    })?;
    let tree = ProcessTree::attach(&child).map_err(|err| {
        error(
            RuntimeErrorKind::Transport,
            format!("Cannot own agy process tree: {err}"),
        )
    })?;
    Ok((child, tree))
}

async fn close_process(child: &mut Child, tree: &mut ProcessTree) -> Result<(), RuntimeError> {
    let terminated = tree.terminate();
    let _ = child.start_kill();
    let reaped = matches!(timeout(CLOSE_LIMIT, child.wait()).await, Ok(Ok(_)));
    if !reaped || terminated.is_err() {
        return Err(error(
            RuntimeErrorKind::Uncertain,
            "Could not confirm agy process cleanup",
        ));
    }
    Ok(())
}

pub(crate) struct Transport {
    child: Child,
    tree: ProcessTree,
    stdin: Option<ChildStdin>,
    stdout: mpsc::Receiver<Result<Frame, RuntimeError>>,
    reader: JoinHandle<()>,
    stderr: JoinHandle<()>,
    next_id: u64,
}

impl Transport {
    pub(crate) fn spawn(
        program: &Path,
        cwd: &Path,
        full_access: bool,
    ) -> Result<Self, RuntimeError> {
        let mut cmd = Command::new(program);
        cmd.arg("acp");
        if full_access {
            cmd.arg("--dangerously-skip-permissions");
        }
        cmd.current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (mut child, tree) = spawn_owned(cmd, "acp")?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let (sender, stdout_rx) = mpsc::channel(INBOX);
        let reader = tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                let item = read_frame(&mut reader).await;
                let stop = item.is_err();
                if sender.send(item).await.is_err() || stop {
                    break;
                }
            }
        });
        let stderr = tokio::spawn(async move {
            // Native stderr can carry OAuth URLs and other private data.
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
        });
        Ok(Self {
            child,
            tree,
            stdin: Some(stdin),
            stdout: stdout_rx,
            reader,
            stderr,
            next_id: 1,
        })
    }

    pub(crate) async fn send(&mut self, msg: &Value) -> Result<(), RuntimeError> {
        let mut bytes = BoundedFrame(Vec::new());
        serde_json::to_writer(&mut bytes, msg)
            .map_err(|_| error(RuntimeErrorKind::Rejected, "ACP outbound frame too large"))?;
        bytes.0.push(b'\n');
        let stdin = self.stdin.as_mut().expect("open transport");
        timeout(WRITE_LIMIT, stdin.write_all(&bytes.0))
            .await
            .map_err(|_| error(RuntimeErrorKind::Transport, "ACP write deadline exceeded"))?
            .map_err(|_| error(RuntimeErrorKind::Transport, "ACP stdin closed"))
    }

    pub(crate) async fn request(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<u64, RuntimeError> {
        let id = self.next_id;
        self.next_id = id
            .checked_add(1)
            .ok_or_else(|| error(RuntimeErrorKind::Transport, "ACP request IDs exhausted"))?;
        self.send(&serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        Ok(id)
    }

    pub(crate) async fn recv(&mut self) -> Result<Frame, RuntimeError> {
        self.stdout
            .recv()
            .await
            .ok_or_else(|| error(RuntimeErrorKind::Transport, "ACP stdout closed"))?
    }

    pub(crate) async fn close(mut self) -> Result<(), RuntimeError> {
        drop(self.stdin.take());
        self.reader.abort();
        self.stderr.abort();
        close_process(&mut self.child, &mut self.tree).await
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.reader.abort();
        self.stderr.abort();
    }
}

struct BoundedFrame(Vec<u8>);

impl io::Write for BoundedFrame {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_FRAME - self.0.len() {
            return Err(io::Error::other("frame limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

async fn read_frame(reader: &mut BufReader<ChildStdout>) -> Result<Frame, RuntimeError> {
    let mut bytes = Vec::new();
    loop {
        let buf = reader
            .fill_buf()
            .await
            .map_err(|_| error(RuntimeErrorKind::Transport, "Cannot read ACP stdout"))?;
        if buf.is_empty() {
            let reason = if bytes.is_empty() {
                "ACP stdout closed"
            } else {
                "Unterminated ACP frame"
            };
            return Err(error(RuntimeErrorKind::Transport, reason));
        }
        let newline = buf.iter().position(|b| *b == b'\n');
        let used = newline.unwrap_or(buf.len());
        if used > MAX_FRAME - bytes.len() {
            return Err(error(
                RuntimeErrorKind::Transport,
                "ACP inbound frame too large",
            ));
        }
        bytes.extend_from_slice(&buf[..used]);
        reader.consume(used + usize::from(newline.is_some()));
        if newline.is_some() {
            return Frame::decode(&bytes);
        }
    }
}

#[cfg(unix)]
struct ProcessTree(Option<i32>);

#[cfg(unix)]
impl ProcessTree {
    fn attach(child: &Child) -> io::Result<Self> {
        child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .filter(|id| *id > 0)
            .map(|id| Self(Some(id)))
            .ok_or_else(|| io::Error::other("invalid process group"))
    }

    fn terminate(&mut self) -> io::Result<()> {
        if let Some(group) = self.0.take() {
            // The child was spawned as leader of its own process group.
            if unsafe { libc::kill(-group, libc::SIGKILL) } != 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::ESRCH) {
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
struct ProcessTree(Option<std::os::windows::io::OwnedHandle>);

#[cfg(windows)]
impl ProcessTree {
    fn attach(child: &Child) -> io::Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use winapi::um::{jobapi2::*, winnt::*};

        // The job handle is owned by this guard and is not inheritable.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let owned = OwnedHandle::from_raw_handle(job.cast());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if AssignProcessToJobObject(
                job,
                child
                    .raw_handle()
                    .ok_or_else(|| io::Error::other("missing process handle"))?
                    .cast(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            debug_assert_eq!(owned.as_raw_handle(), job.cast());
            resume_initial_thread(
                child
                    .id()
                    .ok_or_else(|| io::Error::other("missing agy pid"))?,
            )?;
            Ok(Self(Some(owned)))
        }
    }

    fn terminate(&mut self) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use winapi::um::jobapi2::TerminateJobObject;
        if let Some(job) = self.0.take() {
            if unsafe { TerminateJobObject(job.as_raw_handle().cast(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn resume_initial_thread(pid: u32) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use winapi::um::{
        handleapi::INVALID_HANDLE_VALUE,
        processthreadsapi::{OpenThread, ResumeThread},
        tlhelp32::{
            CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
        },
        winnt::THREAD_SUSPEND_RESUME,
    };

    // The process is still suspended, so the only thread belongs to the launcher itself.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot.cast());
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut valid = Thread32First(snapshot.as_raw_handle().cast(), &mut entry);
        while valid != 0 {
            if entry.th32OwnerProcessID == pid {
                let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                if thread.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let thread = OwnedHandle::from_raw_handle(thread.cast());
                if ResumeThread(thread.as_raw_handle().cast()) == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            entry.dwSize = std::mem::size_of_val(&entry) as u32;
            valid = Thread32Next(snapshot.as_raw_handle().cast(), &mut entry);
        }
    }
    Err(io::Error::other("suspended agy thread not found"))
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}
