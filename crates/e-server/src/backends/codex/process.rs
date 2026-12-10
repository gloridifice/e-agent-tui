use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
};

use tokio::process::{Child, Command};

pub(crate) fn discover() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths).filter(|dir| dir.is_absolute()) {
        let candidate = dir.join(format!("codex{}", std::env::consts::EXE_SUFFIX));
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let arch = match std::env::consts::ARCH {
                "x86_64" => Some(("x64", "x86_64-pc-windows-msvc")),
                "aarch64" => Some(("arm64", "aarch64-pc-windows-msvc")),
                _ => None,
            };
            if let Some((npm_arch, target)) = arch {
                let candidate = dir.join(format!(
                    "node_modules/@openai/codex/node_modules/@openai/codex-win32-{npm_arch}/vendor/{target}/bin/codex.exe"
                ));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub(crate) struct Process {
    // Drop the containment guard before dropping/reaping the child.
    _tree: platform::Tree,
    pub child: Child,
}

impl Process {
    pub(crate) fn spawn(executable: &Path, cwd: &Path) -> io::Result<Self> {
        let mut cmd = Command::new(executable);
        crate::backends::detach_pane_context(&mut cmd);
        cmd.args(["app-server", "--listen", "stdio://"])
            .current_dir(cwd)
            .env_remove("EAGENT_APP_BRIDGE_URL")
            .env_remove("EAGENT_APP_BRIDGE_TOKEN")
            .env_remove("PIE_APP_BRIDGE_URL")
            .env_remove("PIE_APP_BRIDGE_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Never mix native diagnostics (which may contain secrets) with frontend events.
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let (child, tree) = platform::spawn(cmd)?;
        Ok(Self { _tree: tree, child })
    }

    pub(crate) async fn shutdown(mut self) -> io::Result<()> {
        self._tree.stop()?;
        self.child.wait().await.map(|_| ())
    }
}

#[cfg(unix)]
mod platform {
    use super::*;

    pub(crate) struct Tree(Option<i32>);

    impl Tree {
        pub(crate) fn stop(&mut self) -> io::Result<()> {
            let Some(group) = self.0 else { return Ok(()) };
            // The group is created before exec; the group leader has not been reaped.
            if unsafe { libc::kill(-group, libc::SIGKILL) } != 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::ESRCH) {
                    return Err(error);
                }
            }
            self.0 = None;
            Ok(())
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }

    pub(crate) fn spawn(mut cmd: Command) -> io::Result<(Child, Tree)> {
        let child = cmd.process_group(0).spawn()?;
        let group = child
            .id()
            .ok_or_else(|| io::Error::other("missing child pid"))? as i32;
        Ok((child, Tree(Some(group))))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD,
                THREADENTRY32,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            Threading::{
                OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
            },
        },
    };

    pub(crate) struct Tree(OwnedHandle);

    impl Tree {
        pub(crate) fn stop(&mut self) -> io::Result<()> {
            if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    pub(crate) fn spawn(mut cmd: Command) -> io::Result<(Child, Tree)> {
        // Assign the process before its initial thread runs; no launcher can escape
        // containment by forking between spawn and assignment.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = unsafe { OwnedHandle::from_raw_handle(job) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let child = cmd
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()?;
        let handle = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("missing process handle"))?;
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), handle) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("missing child pid"))?;
        resume_initial_thread(pid)?;
        Ok((child, Tree(job)))
    }

    fn resume_initial_thread(pid: u32) -> io::Result<()> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut valid = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
        while valid != 0 {
            if entry.th32OwnerProcessID == pid {
                let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if thread.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            valid = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
        }
        Err(io::Error::other("suspended child thread not found"))
    }
}
