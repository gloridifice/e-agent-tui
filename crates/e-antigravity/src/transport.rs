use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use e_runtime::{RuntimeError, RuntimeErrorKind};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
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
    pub(crate) fn spawn(program: &Path, cwd: &Path) -> Result<Self, RuntimeError> {
        let mut cmd = Command::new(program);
        cmd.arg("acp")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn().map_err(|err| {
            error(
                RuntimeErrorKind::Transport,
                format!(
                    "Cannot start agy acp: {err}. Install and sign in to Antigravity separately."
                ),
            )
        })?;
        let tree = ProcessTree::attach(&child).map_err(|err| {
            error(
                RuntimeErrorKind::Transport,
                format!("Cannot own agy process tree: {err}"),
            )
        })?;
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
        let tree = self.tree.terminate();
        let _ = self.child.start_kill();
        let reaped = matches!(timeout(CLOSE_LIMIT, self.child.wait()).await, Ok(Ok(_)));
        if !reaped || tree.is_err() {
            return Err(error(
                RuntimeErrorKind::Uncertain,
                "Could not confirm agy process cleanup",
            ));
        }
        Ok(())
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

impl Drop for ProcessTree {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}
