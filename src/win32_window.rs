//! Win32 窗口 / 进程查询与提权重启（只读 + 用户确认后的 ShellExecuteW runas）。
//!
//! 与旧版 win32_window.py 对齐：查询失败一律返回 0 / 空串 / None，不抛异常；
//! SendInput 不在这里出现，全部按键注入只属于 win32_input。

use crate::backend::WindowProbe;
use crate::constants::WINDOW_TITLE_MAX_CHARS;

/// 提权重启时允许带入新进程的参数白名单：当前没有参数，绝不透传任意命令行。
pub const RESTART_ARG_WHITELIST: &[&str] = &[];

pub struct Win32Probe;

impl WindowProbe for Win32Probe {
    fn foreground_window(&self) -> isize {
        foreground_window()
    }
    fn window_process_id(&self, hwnd: isize) -> u32 {
        window_process_id(hwnd)
    }
    fn window_title(&self, hwnd: isize) -> String {
        window_title(hwnd)
    }
    fn integrity_level(&self, pid: u32) -> Option<u32> {
        integrity_level(pid)
    }
    fn current_process_id(&self) -> u32 {
        current_process_id()
    }
}

#[cfg(windows)]
mod imp {
    use super::WINDOW_TITLE_MAX_CHARS;
    use std::ffi::c_void;

    type Hwnd = *mut c_void;
    type Handle = *mut c_void;

    #[repr(C)]
    struct SidAndAttributes {
        sid: *mut c_void,
        attributes: u32,
    }
    #[repr(C)]
    struct TokenMandatoryLabel {
        label: SidAndAttributes,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetCurrentProcessId() -> u32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(
            token: Handle,
            class: i32,
            info: *mut c_void,
            len: u32,
            ret: *mut u32,
        ) -> i32;
        fn GetSidSubAuthorityCount(sid: *mut c_void) -> *mut u8;
        fn GetSidSubAuthority(sid: *mut c_void, index: u32) -> *mut u32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: Hwnd,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_INTEGRITY_LEVEL: i32 = 25;
    const SW_SHOWNORMAL: i32 = 1;
    const SHELL_EXECUTE_MIN_SUCCESS: isize = 32;

    pub fn foreground_window() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    pub fn window_process_id(hwnd: isize) -> u32 {
        if hwnd == 0 {
            return 0;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd as Hwnd, &mut pid);
        }
        pid
    }

    pub fn window_title(hwnd: isize) -> String {
        if hwnd == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; WINDOW_TITLE_MAX_CHARS];
        let n = unsafe {
            GetWindowTextW(
                hwnd as Hwnd,
                buf.as_mut_ptr(),
                WINDOW_TITLE_MAX_CHARS as i32,
            )
        };
        if n <= 0 {
            return String::new();
        }
        let n = (n as usize).min(WINDOW_TITLE_MAX_CHARS - 1);
        String::from_utf16_lossy(&buf[..n])
    }

    pub fn integrity_level(pid: u32) -> Option<u32> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut token: Handle = std::ptr::null_mut();
            let result = (|| {
                if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                    return None;
                }
                let mut size = 0u32;
                GetTokenInformation(
                    token,
                    TOKEN_INTEGRITY_LEVEL,
                    std::ptr::null_mut(),
                    0,
                    &mut size,
                );
                if size == 0 {
                    return None;
                }
                let mut buffer = vec![0u8; size as usize];
                if GetTokenInformation(
                    token,
                    TOKEN_INTEGRITY_LEVEL,
                    buffer.as_mut_ptr() as *mut c_void,
                    size,
                    &mut size,
                ) == 0
                {
                    return None;
                }
                let label = &*(buffer.as_ptr() as *const TokenMandatoryLabel);
                let sid = label.label.sid;
                if sid.is_null() {
                    return None;
                }
                let count_ptr = GetSidSubAuthorityCount(sid);
                if count_ptr.is_null() || *count_ptr == 0 {
                    return None;
                }
                let rid = GetSidSubAuthority(sid, (*count_ptr - 1) as u32);
                if rid.is_null() {
                    return None;
                }
                Some(*rid)
            })();
            if !token.is_null() {
                CloseHandle(token);
            }
            CloseHandle(process);
            result
        }
    }

    pub fn current_process_id() -> u32 {
        unsafe { GetCurrentProcessId() }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn restart_as_admin(argv: &[String]) -> bool {
        let safe_args: Vec<&str> = argv
            .iter()
            .map(|s| s.as_str())
            .filter(|a| super::RESTART_ARG_WHITELIST.contains(a))
            .collect();
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(_) => return false,
        };
        let exe_s = exe.to_string_lossy().to_string();
        let params = safe_args.join(" ");
        let op = wide("runas");
        let file = wide(&exe_s);
        let params_w = wide(&params);
        let dir_w = wide(
            &exe.parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
        );
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                params_w.as_ptr(),
                dir_w.as_ptr(),
                SW_SHOWNORMAL,
            )
        };
        result > SHELL_EXECUTE_MIN_SUCCESS
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn foreground_window() -> isize {
        0
    }
    pub fn window_process_id(_hwnd: isize) -> u32 {
        0
    }
    pub fn window_title(_hwnd: isize) -> String {
        String::new()
    }
    pub fn integrity_level(_pid: u32) -> Option<u32> {
        None
    }
    pub fn current_process_id() -> u32 {
        std::process::id()
    }
    pub fn restart_as_admin(_argv: &[String]) -> bool {
        false
    }
}

pub fn foreground_window() -> isize {
    imp::foreground_window()
}
pub fn window_process_id(hwnd: isize) -> u32 {
    imp::window_process_id(hwnd)
}
pub fn window_title(hwnd: isize) -> String {
    imp::window_title(hwnd)
}
pub fn integrity_level(pid: u32) -> Option<u32> {
    imp::integrity_level(pid)
}
pub fn current_process_id() -> u32 {
    imp::current_process_id()
}

/// 以管理员身份重新启动本程序；只带白名单内参数。返回 true 仅表示提权请求已发出。
pub fn restart_as_admin(argv: &[String]) -> bool {
    imp::restart_as_admin(argv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_functions_are_safe_on_bad_handles() {
        assert_eq!(window_process_id(0), 0);
        assert_eq!(window_title(0), "");
        assert_eq!(integrity_level(0), None);
        assert!(current_process_id() != 0);
    }

    #[cfg(windows)]
    #[test]
    fn own_process_has_an_integrity_level() {
        let level = integrity_level(current_process_id());
        assert!(
            level.is_some(),
            "own process integrity level should be readable"
        );
        let rid = level.unwrap();
        assert!(rid >= 0x1000, "unexpected integrity RID {rid:#x}");
    }

    #[test]
    fn whitelist_is_empty() {
        assert!(RESTART_ARG_WHITELIST.is_empty());
    }
}
