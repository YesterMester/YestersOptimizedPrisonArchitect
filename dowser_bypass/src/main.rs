#![no_std]
#![no_main]

use core::arch::naked_asm;
use core::panic::PanicInfo;
use core::ptr::null;

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    unsafe { ExitProcess(1) }
}

#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

#[no_mangle]
pub unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n {
        *dst.add(i) = *src.add(i);
        i += 1;
    }
    dst
}

#[no_mangle]
pub unsafe extern "C" fn memset(dst: *mut u8, val: i32, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n {
        *dst.add(i) = val as u8;
        i += 1;
    }
    dst
}

#[no_mangle]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n {
        let da = *a.add(i);
        let db = *b.add(i);
        if da != db {
            return (da as i32) - (db as i32);
        }
        i += 1;
    }
    0
}

// Marker checked by Yester's Patcher to detect whether Skip Launcher is active.
#[used]
#[no_mangle]
pub static YESTER_DOWSER_MARKER: [u8; 24] = *b"YESTER_DOWSER_BYPASS_V1\0";

#[no_mangle]
#[unsafe(naked)]
pub unsafe extern "C" fn __chkstk() {
    naked_asm!(
        "push rcx",
        "push rax",
        "cmp rax, 0x1000",
        "lea rcx, [rsp + 24]",
        "jb 2f",
        "1:",
        "sub rcx, 0x1000",
        "test [rcx], rcx",
        "sub rax, 0x1000",
        "cmp rax, 0x1000",
        "ja 1b",
        "2:",
        "sub rcx, rax",
        "test [rcx], rcx",
        "pop rax",
        "pop rcx",
        "ret",
    );
}

#[no_mangle]
pub static _fltused: i32 = 0;

type Handle = isize;
const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFF_FFFF;
const INFINITE: u32 = 0xFFFF_FFFF;

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: Handle,
    h_std_output: Handle,
    h_std_error: Handle,
}

#[repr(C)]
struct ProcessInformation {
    h_process: Handle,
    h_thread: Handle,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleFileNameW(hmodule: Handle, buf: *mut u16, nsize: u32) -> u32;
    fn GetCommandLineW() -> *const u16;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn CreateProcessW(
        app_name: *const u16,
        cmd_line: *mut u16,
        proc_attrs: *const u8,
        thread_attrs: *const u8,
        inherit_handles: i32,
        creation_flags: u32,
        env: *const u8,
        cur_dir: *const u16,
        si: *const StartupInfoW,
        pi: *mut ProcessInformation,
    ) -> i32;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn GetExitCodeProcess(handle: Handle, code: *mut u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn ExitProcess(code: u32) -> !;
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: Handle, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

struct WBuf<const N: usize> {
    data: [u16; N],
    len: usize,
}

impl<const N: usize> WBuf<N> {
    fn new() -> Self {
        Self { data: [0; N], len: 0 }
    }
    fn push_u16(&mut self, c: u16) {
        if self.len + 1 < N {
            self.data[self.len] = c;
            self.len += 1;
            self.data[self.len] = 0;
        }
    }
    fn push_ascii(&mut self, s: &[u8]) {
        for &b in s {
            self.push_u16(b as u16);
        }
    }
    fn push_slice(&mut self, s: &[u16]) {
        for &c in s {
            if c == 0 { break; }
            self.push_u16(c);
        }
    }
    fn as_ptr(&self) -> *const u16 {
        self.data.as_ptr()
    }
    fn as_mut_ptr(&mut self) -> *mut u16 {
        self.data.as_mut_ptr()
    }
}

fn strip_last_sep(buf: &[u16], len: usize) -> usize {
    let mut i = len;
    while i > 0 {
        i -= 1;
        if buf[i] == b'\\' as u16 || buf[i] == b'/' as u16 {
            return i;
        }
    }
    0
}

unsafe fn file_exists(path: *const u16) -> bool {
    let attr = GetFileAttributesW(path);
    attr != INVALID_FILE_ATTRIBUTES && (attr & 0x10) == 0
}

unsafe fn skip_argv0(mut p: *const u16) -> *const u16 {
    if p.is_null() {
        return p;
    }
    while *p == b' ' as u16 || *p == b'\t' as u16 {
        p = p.add(1);
    }
    if *p == b'"' as u16 {
        p = p.add(1);
        while *p != 0 && *p != b'"' as u16 {
            p = p.add(1);
        }
        if *p == b'"' as u16 {
            p = p.add(1);
        }
    } else {
        while *p != 0 && *p != b' ' as u16 && *p != b'\t' as u16 {
            p = p.add(1);
        }
    }
    while *p == b' ' as u16 || *p == b'\t' as u16 {
        p = p.add(1);
    }
    p
}

#[no_mangle]
pub unsafe extern "system" fn WinMainCRTStartup() -> ! {
    // Touch marker so linker keeps it with /OPT:REF
    let _ = core::ptr::read_volatile(&YESTER_DOWSER_MARKER[0]);

    let mut self_path = [0u16; 1024];
    let n = GetModuleFileNameW(0, self_path.as_mut_ptr(), 1023) as usize;
    if n == 0 {
        ExitProcess(1);
    }

    // self_path is "...\Prison Architect\Launcher\dowser.exe"
    let launcher_dir_len = strip_last_sep(&self_path, n);
    let parent_dir_len = strip_last_sep(&self_path, launcher_dir_len);

    let mut game_dir = WBuf::<1024>::new();
    let mut exe_path = WBuf::<1024>::new();

    // Primary: parent directory (..\Prison Architect64.exe)
    if parent_dir_len > 0 {
        game_dir.push_slice(&self_path[..parent_dir_len]);
        exe_path.push_slice(&self_path[..parent_dir_len]);
        exe_path.push_ascii(b"\\Prison Architect64.exe");
    }

    // Fallback: same directory as executable
    if exe_path.len == 0 || !file_exists(exe_path.as_ptr()) {
        game_dir = WBuf::new();
        exe_path = WBuf::new();
        game_dir.push_slice(&self_path[..launcher_dir_len]);
        exe_path.push_slice(&self_path[..launcher_dir_len]);
        exe_path.push_ascii(b"\\Prison Architect64.exe");
    }

    if !file_exists(exe_path.as_ptr()) {
        let mut msg = WBuf::<256>::new();
        let mut cap = WBuf::<64>::new();
        msg.push_ascii(b"Could not find Prison Architect64.exe.\nRestore Launcher\\dowser.exe.yester_bak or re-run Yester's Performance Patcher.");
        cap.push_ascii(b"Yester's Launcher Bypass");
        MessageBoxW(0, msg.as_ptr(), cap.as_ptr(), 0x10);
        ExitProcess(2);
    }

    // Build command line: "<exe_path>" --launched-from-launcher <forwarded_args>
    let mut cmd = WBuf::<2048>::new();
    cmd.push_u16(b'"' as u16);
    cmd.push_slice(&exe_path.data[..exe_path.len]);
    cmd.push_ascii(b"\" --launched-from-launcher");

    let mut rest = skip_argv0(GetCommandLineW());
    if !rest.is_null() && *rest != 0 {
        cmd.push_u16(b' ' as u16);
        while *rest != 0 {
            cmd.push_u16(*rest);
            rest = rest.add(1);
        }
    }

    let mut si: StartupInfoW = core::mem::zeroed();
    si.cb = core::mem::size_of::<StartupInfoW>() as u32;
    let mut pi: ProcessInformation = core::mem::zeroed();

    let ok = CreateProcessW(
        exe_path.as_ptr(),
        cmd.as_mut_ptr(),
        null(),
        null(),
        0,
        0,
        null(),
        game_dir.as_ptr(),
        &si,
        &mut pi,
    );

    if ok == 0 {
        let mut msg = WBuf::<256>::new();
        let mut cap = WBuf::<64>::new();
        msg.push_ascii(b"Failed to start Prison Architect64.exe.");
        cap.push_ascii(b"Yester's Launcher Bypass");
        MessageBoxW(0, msg.as_ptr(), cap.as_ptr(), 0x10);
        ExitProcess(3);
    }

    // Wait for game to exit so Steam Overlay / Playing status / Cloud Sync work normally.
    WaitForSingleObject(pi.h_process, INFINITE);
    let mut exit_code: u32 = 0;
    GetExitCodeProcess(pi.h_process, &mut exit_code);
    CloseHandle(pi.h_thread);
    CloseHandle(pi.h_process);
    ExitProcess(exit_code);
}
