use std::{mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr};

use anyhow::{ensure, Result};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::CreateDirectoryW,
    System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
};

pub(super) fn create_private_directory(path: &Path) -> Result<()> {
    let sddl: Vec<u16> = "D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)"
        .encode_utf16()
        .chain([0])
        .collect();
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: Both strings are NUL-terminated. The allocated descriptor is freed after CreateDirectoryW.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let result = CreateDirectoryW(path.as_ptr(), &security);
        let error = (result == 0).then(std::io::Error::last_os_error);
        LocalFree(descriptor);
        error.map_or(Ok(()), |error| Err(error.into()))
    }
}

#[repr(C)]
struct ProcessBasicInformation {
    exit_status: i32,
    peb_address: *mut std::ffi::c_void,
    affinity_mask: usize,
    base_priority: i32,
    unique_process_id: usize,
    parent_process_id: usize,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(
        process: HANDLE,
        class: u32,
        buffer: *mut ProcessBasicInformation,
        length: u32,
        returned_length: *mut u32,
    ) -> i32;
}

fn parent(handle: HANDLE) -> Result<u32> {
    let mut info = std::mem::MaybeUninit::<ProcessBasicInformation>::uninit();
    let mut length = 0;
    let expected = size_of::<ProcessBasicInformation>() as u32;
    // SAFETY: Handle is supplied by GetCurrentProcess/OpenProcess; buffer is sized for class 0.
    let status =
        unsafe { NtQueryInformationProcess(handle, 0, info.as_mut_ptr(), expected, &mut length) };
    ensure!(
        status >= 0 && length == expected,
        "Cannot verify editor shell process identity"
    );
    // SAFETY: A successful sized query initialized the buffer.
    Ok(u32::try_from(
        unsafe { info.assume_init() }.parent_process_id,
    )?)
}

pub(super) fn parent_pid() -> Result<u32> {
    // SAFETY: GetCurrentProcess returns a borrowed pseudohandle.
    parent(unsafe { GetCurrentProcess() })
}

pub(super) fn editor_console_ready(shell: u32, helper: u32, editor: u32) -> bool {
    use winapi::um::{
        consoleapi::GetConsoleMode,
        processenv::GetStdHandle,
        winbase::STD_INPUT_HANDLE,
        wincon::{GetConsoleProcessList, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT},
    };
    let mut pids = [0u32; 3];
    let mut mode = 0;
    // SAFETY: Output buffers are valid; GetStdHandle returns a borrowed console handle.
    unsafe {
        GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) == 3
            && [shell, helper, editor].iter().all(|pid| pids.contains(pid))
            && GetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), &mut mode) != 0
            && mode & (ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT) == 0
    }
}

pub(super) fn descends_from(mut child: u32, ancestor: u32) -> bool {
    for _ in 0..16 {
        if child == ancestor {
            return child != 0;
        }
        // SAFETY: Query-only handle opened for a PID; always closed below.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, child) };
        if handle.is_null() {
            return false;
        }
        let result = parent(handle);
        // SAFETY: This handle was opened above and is still live.
        unsafe { CloseHandle(handle) };
        let Ok(pid) = result else {
            return false;
        };
        if pid == 0 || pid == child {
            return false;
        }
        child = pid;
    }
    false
}
