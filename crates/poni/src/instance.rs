//! One island at a time. A second start of the same copy leaves (the island
//! already running stays); a start of another copy, such as a newer exe
//! someone just downloaded, closes the one running and takes its place, so
//! opening a new version never does nothing.

use crate::window::ISLAND_CLASS;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

/// How long the running copy gets to save and leave.
const LEAVE_MS: u32 = 5_000;

/// Another copy is running (the island's mutex exists). True when it was a
/// different exe and it has left, so this one starts; false to leave.
pub fn take_over() -> bool {
    let Ok(hwnd) = (unsafe { FindWindowW(ISLAND_CLASS, PCWSTR::null()) }) else { return false };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return false;
    }
    let Ok(proc) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) }) else { return false };
    let theirs = image_path(proc);
    let mine = std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned());
    let other_copy = match (theirs.as_deref(), mine.as_deref()) {
        (Some(t), Some(m)) => !same_path(t, m),
        _ => false,
    };
    let left = other_copy && {
        crate::pinfo!("another copy is running ({}); closing it", theirs.as_deref().unwrap_or("?"));
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let done = unsafe { WaitForSingleObject(proc, LEAVE_MS) } == WAIT_OBJECT_0;
        if !done {
            crate::pwarn!("the other copy didn't leave in time; exiting");
        }
        done
    };
    unsafe {
        let _ = CloseHandle(proc);
    }
    left
}

fn image_path(proc: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Windows paths: case doesn't matter, and either slash.
pub fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches('"').replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::same_path;

    #[test]
    fn paths_compare_like_windows() {
        assert!(same_path(r"C:\Users\R\Documents\Dynamic Atrio\poni.exe", r"c:\users\r\documents\dynamic atrio\POni.EXE"));
        assert!(same_path(r#""C:\a\b.exe""#, "C:/a/b.exe"));
        assert!(!same_path(r"C:\a\DynamicAtrio-0.4.0.exe", r"C:\a\DynamicAtrio-0.5.1.exe"));
    }
}
