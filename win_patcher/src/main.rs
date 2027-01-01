#![no_std]
#![no_main]
#![allow(static_mut_refs)]

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;

static EMBEDDED_GLU32_DLL: &[u8] = include_bytes!("../../dll/glu32.dll");
static EMBEDDED_DOWSER_BYPASS_EXE: &[u8] = include_bytes!("../../dowser_bypass/dowser_bypass.exe");

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    unsafe { ExitProcess(1) }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    core::arch::asm!(
        "rep movsb",
        inout("rdi") dst => _,
        inout("rsi") src => _,
        inout("rcx") n => _,
        options(nostack, preserves_flags),
    );
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut u8, val: i32, n: usize) -> *mut u8 {
    core::arch::asm!(
        "rep stosb",
        inout("rdi") dst => _,
        in("al") val as u8,
        inout("rcx") n => _,
        options(nostack, preserves_flags),
    );
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if (dst as usize) <= (src as usize) {
        memcpy(dst, src, n)
    } else {
        let mut i = n;
        while i > 0 {
            i -= 1;
            *dst.add(i) = *src.add(i);
        }
        dst
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        let da = *a.add(i);
        let db = *b.add(i);
        if da != db {
            return da as i32 - db as i32;
        }
    }
    0
}

// Windows x64 stack probe for frames >= 4KB (probes each 4KB page downward)
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn __chkstk() {
    core::arch::naked_asm!(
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

// ============================================================================
// Win32 FFI Types & Imports
// ============================================================================

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hfont = *mut c_void;
type Hbrush = *mut c_void;
type Hcursor = *mut c_void;
type Hkey = usize;

const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const INVALID_HANDLE_VALUE: usize = usize::MAX;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 0x0000_0001;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const MOVEFILE_REPLACE_EXISTING: u32 = 0x01;

const HKEY_CURRENT_USER: Hkey = 0x8000_0001;
const HKEY_LOCAL_MACHINE: Hkey = 0x8000_0002;
const KEY_READ: u32 = 0x20019;

const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;

const BS_PUSHBUTTON: u32 = 0x0000_0000;
const BS_DEFPUSHBUTTON: u32 = 0x0000_0001;
const BS_AUTOCHECKBOX: u32 = 0x0000_0003;
const BS_GROUPBOX: u32 = 0x0000_0007;

const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_READONLY: u32 = 0x0800;

const CBS_DROPDOWNLIST: u32 = 0x0003;
const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_SETCURSEL: u32 = 0x014E;

const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;

const WM_DESTROY: u32 = 0x0002;
const WM_SETFONT: u32 = 0x0030;
const WM_COMMAND: u32 = 0x0111;

const SW_SHOW: i32 = 5;
const IDC_ARROW: usize = 32512;
const COLOR_BTNFACE: i32 = 15;
const DEFAULT_GUI_FONT: i32 = 17;
const GMEM_MOVEABLE: u32 = 0x0002;
const CF_UNICODETEXT: u32 = 13;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const MB_ICONERROR: u32 = 0x0000_0010;
const COINIT_APARTMENTTHREADED: u32 = 0x2;
const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
const BIF_NEWDIALOGSTYLE: u32 = 0x0040;

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: *mut c_void,
    h_cursor: Hcursor,
    hbr_background: Hbrush,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: *mut c_void,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct BrowseInfoW {
    hwnd_owner: Hwnd,
    pidl_root: *const c_void,
    psz_display_name: *mut u16,
    lpsz_title: *const u16,
    ul_flags: u32,
    lpfn: *const c_void,
    l_param: isize,
    i_image: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
    fn GetModuleFileNameW(module: Hinstance, buf: *mut u16, size: u32) -> u32;
    fn GetCommandLineW() -> *const u16;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        sec: *const c_void,
        disp: u32,
        flags: u32,
        tmpl: *mut c_void,
    ) -> usize;
    fn ReadFile(h: usize, buf: *mut u8, len: u32, read: *mut u32, ov: *mut c_void) -> i32;
    fn WriteFile(h: usize, buf: *const u8, len: u32, written: *mut u32, ov: *mut c_void) -> i32;
    fn CloseHandle(h: usize) -> i32;
    fn DeleteFileW(path: *const u16) -> i32;
    fn MoveFileExW(src: *const u16, dst: *const u16, flags: u32) -> i32;
    fn GetProcAddress(module: Hinstance, name: *const u8) -> *const c_void;
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalLock(mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(mem: *mut c_void) -> i32;
    fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    fn GetFileSize(h: usize, high: *mut u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(wc: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: usize,
        instance: Hinstance,
        param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn UpdateWindow(hwnd: Hwnd) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn SendMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    fn SetWindowTextW(hwnd: Hwnd, txt: *const u16) -> i32;
    fn EnableWindow(hwnd: Hwnd, enable: i32) -> i32;
    fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, utype: u32) -> i32;
    fn LoadCursorW(inst: Hinstance, name: usize) -> Hcursor;
    fn OpenClipboard(hwnd: Hwnd) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(fmt: u32, mem: *mut c_void) -> *mut c_void;
    fn CloseClipboard() -> i32;
    fn GetSysColorBrush(idx: i32) -> Hbrush;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        ori: i32,
        weight: i32,
        italic: u32,
        under: u32,
        strike: u32,
        charset: u32,
        out_prec: u32,
        clip_prec: u32,
        qual: u32,
        pitch: u32,
        face: *const u16,
    ) -> Hfont;
    fn GetStockObject(i: i32) -> Hfont;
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
    ) -> usize;
    fn SHBrowseForFolderW(bi: *mut BrowseInfoW) -> *mut c_void;
    fn SHGetPathFromIDListW(pidl: *const c_void, out: *mut u16) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
    fn CoTaskMemFree(pv: *mut c_void);
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(key: Hkey, sub: *const u16, opt: u32, sam: u32, out: *mut Hkey) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        name: *const u16,
        res: *mut u32,
        typ: *mut u32,
        data: *mut u8,
        len: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
}

// ============================================================================
// Fixed-Capacity UTF-16 & ASCII Buffers (Zero Heap!)
// ============================================================================

struct WBuf<const N: usize> {
    buf: [u16; N],
    len: usize,
}

impl<const N: usize> WBuf<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    fn push_ascii(&mut self, s: &[u8]) {
        for &b in s {
            if self.len + 1 >= N {
                break;
            }
            self.buf[self.len] = b as u16;
            self.len += 1;
        }
        self.buf[self.len] = 0;
    }

    fn push_wslice(&mut self, s: &[u16]) {
        for &c in s {
            if c == 0 || self.len + 1 >= N {
                break;
            }
            self.buf[self.len] = c;
            self.len += 1;
        }
        self.buf[self.len] = 0;
    }

    fn as_ptr(&self) -> *const u16 {
        self.buf.as_ptr()
    }

    fn as_slice(&self) -> &[u16] {
        &self.buf[..self.len]
    }
}

struct ABuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> ABuf<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    fn push(&mut self, s: &[u8]) {
        for &b in s {
            if self.len >= N {
                break;
            }
            self.buf[self.len] = b;
            self.len += 1;
        }
    }

    fn push_u32(&mut self, mut v: u32) {
        let mut tmp = [0u8; 12];
        let mut i = 12;
        if v == 0 {
            i -= 1;
            tmp[i] = b'0';
        } else {
            while v > 0 {
                i -= 1;
                tmp[i] = b'0' + (v % 10) as u8;
                v /= 10;
            }
        }
        self.push(&tmp[i..]);
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

fn w_lit<const N: usize>(s: &[u8]) -> WBuf<N> {
    let mut w = WBuf::<N>::new();
    w.push_ascii(s);
    w
}

fn join_path(dir: &[u16], file: &[u8]) -> WBuf<520> {
    let mut out = WBuf::<520>::new();
    out.push_wslice(dir);
    while out.len > 0 && (out.buf[out.len - 1] == b'\\' as u16 || out.buf[out.len - 1] == b'/' as u16) {
        out.len -= 1;
        out.buf[out.len] = 0;
    }
    out.push_ascii(b"\\");
    out.push_ascii(file);
    out
}

unsafe fn file_exists(path: *const u16) -> bool {
    GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES
}

unsafe fn is_running_under_wine() -> bool {
    let ntdll = w_lit::<16>(b"ntdll.dll");
    let h = GetModuleHandleW(ntdll.as_ptr());
    if h.is_null() {
        return false;
    }
    !GetProcAddress(h, b"wine_get_version\0".as_ptr()).is_null()
}

unsafe fn detect_tyrs_section(exe_path: *const u16) -> bool {
    let h = CreateFileW(
        exe_path,
        GENERIC_READ,
        FILE_SHARE_READ,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut hdr = [0u8; 4096];
    let mut nread = 0u32;
    let ok = ReadFile(h, hdr.as_mut_ptr(), hdr.len() as u32, &mut nread, ptr::null_mut());
    CloseHandle(h);
    if ok == 0 || nread < 0x100 || hdr[0] != b'M' || hdr[1] != b'Z' {
        return false;
    }
    let pe = u32::from_le_bytes([hdr[0x3c], hdr[0x3d], hdr[0x3e], hdr[0x3f]]) as usize;
    if pe + 24 >= nread as usize || &hdr[pe..pe + 4] != b"PE\0\0" {
        return false;
    }
    let nsec = u16::from_le_bytes([hdr[pe + 6], hdr[pe + 7]]) as usize;
    let opt = u16::from_le_bytes([hdr[pe + 20], hdr[pe + 21]]) as usize;
    let base = pe + 24 + opt;
    for i in 0..nsec {
        let o = base + i * 40;
        if o + 8 > nread as usize {
            break;
        }
        if &hdr[o..o + 5] == b".tyrs" {
            return true;
        }
    }
    false
}

unsafe fn read_reg_steam_dir(root: Hkey, subkey: &[u8], valname: &[u8]) -> Option<WBuf<520>> {
    let sk = w_lit::<128>(subkey);
    let vn = w_lit::<64>(valname);
    let mut hk: Hkey = 0;
    if RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_READ, &mut hk) != 0 {
        return None;
    }
    let mut raw = [0u16; 320];
    let mut typ = 0u32;
    let mut cb = (raw.len() * 2) as u32;
    let res = RegQueryValueExW(
        hk,
        vn.as_ptr(),
        ptr::null_mut(),
        &mut typ,
        raw.as_mut_ptr() as *mut u8,
        &mut cb,
    );
    RegCloseKey(hk);
    if res != 0 || cb < 4 {
        return None;
    }
    let mut out = WBuf::<520>::new();
    for &c in raw.iter() {
        if c == 0 {
            break;
        }
        let ch = if c == b'/' as u16 { b'\\' as u16 } else { c };
        if out.len + 1 < 520 {
            out.buf[out.len] = ch;
            out.len += 1;
        }
    }
    out.buf[out.len] = 0;
    let cand = join_path(out.as_slice(), b"steamapps\\common\\Prison Architect");
    let exe = join_path(cand.as_slice(), b"Prison Architect64.exe");
    if file_exists(exe.as_ptr()) {
        Some(cand)
    } else {
        None
    }
}

unsafe fn auto_detect_game_dir() -> WBuf<520> {
    // 1. Same directory as this .exe
    let mut me = [0u16; 520];
    let n = GetModuleFileNameW(ptr::null_mut(), me.as_mut_ptr(), 520) as usize;
    if n > 0 {
        let mut last_sep = 0;
        for i in 0..n {
            if me[i] == b'\\' as u16 || me[i] == b'/' as u16 {
                last_sep = i;
            }
        }
        if last_sep > 0 {
            let mut dir = WBuf::<520>::new();
            dir.push_wslice(&me[..last_sep]);
            let exe = join_path(dir.as_slice(), b"Prison Architect64.exe");
            if file_exists(exe.as_ptr()) {
                return dir;
            }
        }
    }

    // 2. Steam Registry keys (native Windows & Wine)
    if let Some(d) = read_reg_steam_dir(HKEY_CURRENT_USER, b"Software\\Valve\\Steam", b"SteamPath") {
        return d;
    }
    if let Some(d) = read_reg_steam_dir(
        HKEY_LOCAL_MACHINE,
        b"SOFTWARE\\WOW6432Node\\Valve\\Steam",
        b"InstallPath",
    ) {
        return d;
    }
    if let Some(d) = read_reg_steam_dir(HKEY_LOCAL_MACHINE, b"SOFTWARE\\Valve\\Steam", b"InstallPath") {
        return d;
    }

    // 3. Common ProtonTricks / Steam Deck Z: paths & Windows drives
    let candidates: [&[u8]; 10] = [
        b"Z:\\home\\deck\\.local\\share\\Steam\\steamapps\\common\\Prison Architect",
        b"Z:\\run\\media\\mmcblk0p1\\steamapps\\common\\Prison Architect",
        b"C:\\Program Files (x86)\\Steam\\steamapps\\common\\Prison Architect",
        b"C:\\Program Files\\Steam\\steamapps\\common\\Prison Architect",
        b"D:\\SteamLibrary\\steamapps\\common\\Prison Architect",
        b"D:\\Steam\\steamapps\\common\\Prison Architect",
        b"E:\\SteamLibrary\\steamapps\\common\\Prison Architect",
        b"F:\\SteamLibrary\\steamapps\\common\\Prison Architect",
        b"C:\\Games\\Prison Architect",
        b"D:\\Games\\Prison Architect",
    ];
    for c in candidates {
        let dir = w_lit::<520>(c);
        let exe = join_path(dir.as_slice(), b"Prison Architect64.exe");
        if file_exists(exe.as_ptr()) {
            return dir;
        }
    }

    if is_running_under_wine() {
        w_lit::<520>(b"Z:\\home\\deck\\.local\\share\\Steam\\steamapps\\common\\Prison Architect")
    } else {
        w_lit::<520>(b"C:\\Program Files (x86)\\Steam\\steamapps\\common\\Prison Architect")
    }
}

// ============================================================================
// Patch Config & INI Read/Write
// ============================================================================

#[derive(Copy, Clone)]
struct PatchConfig {
    proton_fast_heap: bool, // true = auto, false = off
    planning_dirty_fix: bool,
    subsidence_cull: bool,
    dlc9_overlay_cull: bool,
    disable_dev_profiler: bool,
    navgraph_fast_node: bool,
    astar_cell_opt: bool,
    astar_sparse_zero: bool,
    world_grid_copy_opt: bool,
    sort_order_cache: bool,
    water_pipe_opt: bool,
    lua_unpause_pacer: bool,
    spatial_grid_opt: bool,
    render_frustum_cull: bool,
    navgraph_pacing: bool,
    room_nearby_opt: bool, // controls room_objects_cache + get_nearby_opt + fast_world_load
    multicore_simulation: bool,
    fast_startup_cache: bool,
    startup_mode: u8, // 0=vanilla, 1=main_menu (recommended), 2=new_prison
    skip_launcher: bool,
    worker_threads: u32,      // 0 = auto, 3..=12
}

impl PatchConfig {
    const fn recommended() -> Self {
        Self {
            proton_fast_heap: true,
            planning_dirty_fix: true,
            subsidence_cull: true,
            dlc9_overlay_cull: true,
            disable_dev_profiler: true,
            navgraph_fast_node: true,
            astar_cell_opt: true,
            astar_sparse_zero: true,
            world_grid_copy_opt: true,
            sort_order_cache: true,
            water_pipe_opt: true,
            lua_unpause_pacer: true,
            spatial_grid_opt: true,
            render_frustum_cull: true,
            navgraph_pacing: true,
            room_nearby_opt: true,
            multicore_simulation: true,
            fast_startup_cache: true,
            startup_mode: 1, // main_menu
            skip_launcher: true,
            worker_threads: 0,
        }
    }

    const fn heap_only() -> Self {
        Self {
            proton_fast_heap: true,
            planning_dirty_fix: false,
            subsidence_cull: false,
            dlc9_overlay_cull: false,
            disable_dev_profiler: false,
            navgraph_fast_node: false,
            astar_cell_opt: false,
            astar_sparse_zero: false,
            world_grid_copy_opt: false,
            sort_order_cache: false,
            water_pipe_opt: false,
            lua_unpause_pacer: false,
            spatial_grid_opt: false,
            render_frustum_cull: false,
            navgraph_pacing: false,
            room_nearby_opt: false,
            multicore_simulation: false,
            fast_startup_cache: false,
            startup_mode: 0, // vanilla
            skip_launcher: false,
            worker_threads: 3,
        }
    }

    fn write_ini_bytes(&self, out: &mut ABuf<2048>) {
        out.push(b"# YestersOptimizedPrisonArchitect v3.4.1\r\n");
        out.push(b"# Compatible with Tyr's Prison Architect Community Patch (before or after):\r\n");
        out.push(b"# https://github.com/Tyr077/tyrs-prison-architect-community-patch\r\n\r\n");
        out.push(b"proton_fast_heap=");
        out.push(if self.proton_fast_heap { b"auto\r\n" } else { b"off\r\n" });
        let pairs: [(&[u8], bool); 21] = [
            (b"planning_dirty_fix", self.planning_dirty_fix),
            (b"subsidence_cull", self.subsidence_cull),
            (b"dlc9_overlay_cull", self.dlc9_overlay_cull),
            (b"disable_dev_profiler", self.disable_dev_profiler),
            (b"navgraph_fast_node", self.navgraph_fast_node),
            (b"world_grid_copy_opt", self.world_grid_copy_opt),
            (b"sort_order_cache", self.sort_order_cache),
            (b"water_pipe_opt", self.water_pipe_opt),
            (b"lua_unpause_pacer", self.lua_unpause_pacer),
            (b"spatial_grid_opt", self.spatial_grid_opt),
            (b"astar_cell_opt", self.astar_cell_opt),
            (b"render_frustum_cull", self.render_frustum_cull),
            (b"astar_sparse_zero", self.astar_sparse_zero),
            (b"room_objects_cache", self.room_nearby_opt),
            (b"get_nearby_opt", self.room_nearby_opt),
            (b"fast_world_load", self.room_nearby_opt),
            (b"main_thread_render_opt", self.render_frustum_cull),
            (b"parallel_render_engine", self.render_frustum_cull),
            (b"multicore_simulation", self.multicore_simulation),
            (b"fast_startup_cache", self.fast_startup_cache),
            (b"navgraph_pacing", self.navgraph_pacing),
        ];
        for (k, v) in pairs {
            out.push(k);
            out.push(if v { b"=1\r\n" } else { b"=0\r\n" });
        }
        out.push(b"startup_mode=");
        out.push(match self.startup_mode {
            1 => b"main_menu\r\n",
            2 => b"new_prison\r\n",
            _ => b"vanilla\r\n",
        });
        out.push(b"worker_threads=");
        if self.worker_threads == 0 {
            out.push(b"auto\r\n");
        } else {
            out.push_u32(self.worker_threads);
            out.push(b"\r\n");
        }
    }
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() && (s[0] == b' ' || s[0] == b'\t' || s[0] == b'\r' || s[0] == b'\n') {
        s = &s[1..];
    }
    while !s.is_empty()
        && (s[s.len() - 1] == b' '
            || s[s.len() - 1] == b'\t'
            || s[s.len() - 1] == b'\r'
            || s[s.len() - 1] == b'\n')
    {
        s = &s[..s.len() - 1];
    }
    s
}

fn parse_u32(s: &[u8]) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    let mut v = 0u32;
    for &b in s {
        if b < b'0' || b > b'9' {
            return None;
        }
        v = v.saturating_mul(10).saturating_add((b - b'0') as u32);
    }
    Some(v)
}

unsafe fn load_ini_into_cfg(dir: &[u16], cfg: &mut PatchConfig) {
    let p = join_path(dir, b"yester_perf.ini");
    let h = CreateFileW(
        p.as_ptr(),
        GENERIC_READ,
        FILE_SHARE_READ,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return;
    }
    let mut buf = [0u8; 4096];
    let mut n = 0u32;
    let ok = ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut n, ptr::null_mut());
    CloseHandle(h);
    if ok == 0 || n == 0 {
        return;
    }
    let data = &buf[..n as usize];
    let mut i = 0usize;
    while i < data.len() {
        let start = i;
        while i < data.len() && data[i] != b'\n' {
            i += 1;
        }
        let line = trim_ascii(&data[start..i]);
        i += 1;
        if line.is_empty() || line[0] == b'#' || line[0] == b';' {
            continue;
        }
        let mut eq = usize::MAX;
        for (j, &b) in line.iter().enumerate() {
            if b == b'=' {
                eq = j;
                break;
            }
        }
        if eq == usize::MAX {
            continue;
        }
        let k = trim_ascii(&line[..eq]);
        let v = trim_ascii(&line[eq + 1..]);
        let b = v == b"1" || v == b"true" || v == b"on" || v == b"yes" || v == b"auto";
        if k == b"proton_fast_heap" {
            cfg.proton_fast_heap = b;
        } else if k == b"planning_dirty_fix" {
            cfg.planning_dirty_fix = b;
        } else if k == b"subsidence_cull" {
            cfg.subsidence_cull = b;
        } else if k == b"dlc9_overlay_cull" {
            cfg.dlc9_overlay_cull = b;
        } else if k == b"disable_dev_profiler" {
            cfg.disable_dev_profiler = b;
        } else if k == b"navgraph_fast_node" {
            cfg.navgraph_fast_node = b;
        } else if k == b"astar_cell_opt" {
            cfg.astar_cell_opt = b;
        } else if k == b"astar_sparse_zero" {
            cfg.astar_sparse_zero = b;
        } else if k == b"room_objects_cache" || k == b"get_nearby_opt" || k == b"fast_world_load" {
            cfg.room_nearby_opt = b;
        } else if k == b"fast_startup_cache" {
            cfg.fast_startup_cache = b;
        } else if k == b"startup_mode" {
            cfg.startup_mode = if v == b"vanilla" || v == b"0" {
                0
            } else if v == b"new_prison" || v == b"2" {
                2
            } else {
                1
            };
        } else if k == b"skip_attract_screen" {
            cfg.startup_mode = if b { 1 } else { 0 };
        } else if k == b"world_grid_copy_opt" {
            cfg.world_grid_copy_opt = b;
        } else if k == b"sort_order_cache" {
            cfg.sort_order_cache = b;
        } else if k == b"water_pipe_opt" {
            cfg.water_pipe_opt = b;
        } else if k == b"lua_unpause_pacer" {
            cfg.lua_unpause_pacer = b;
        } else if k == b"spatial_grid_opt" {
            cfg.spatial_grid_opt = b;
        } else if k == b"render_frustum_cull" {
            cfg.render_frustum_cull = b;
        } else if k == b"navgraph_pacing" {
            cfg.navgraph_pacing = b;
        } else if k == b"multicore_simulation" {
            cfg.multicore_simulation = b;
        } else if k == b"worker_threads" {
            cfg.worker_threads = if v == b"auto" { 0 } else { parse_u32(v).unwrap_or(0) };
        }
    }
}

unsafe fn write_file_all(path: *const u16, data: &[u8]) -> bool {
    let h = CreateFileW(
        path,
        GENERIC_WRITE,
        FILE_SHARE_READ,
        ptr::null(),
        CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut written = 0u32;
    let ok = WriteFile(h, data.as_ptr(), data.len() as u32, &mut written, ptr::null_mut());
    CloseHandle(h);
    ok != 0 && written as usize == data.len()
}

/// Does this file contain these bytes?
unsafe fn file_contains(path: *const u16, needle: &[u8]) -> bool {
    let h = CreateFileW(
        path,
        GENERIC_READ,
        FILE_SHARE_READ,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut buf = [0u8; 16384];
    let mut kept = 0usize; // the end of the last part, in case the bytes lie across two parts
    let mut found = false;
    loop {
        let mut n = 0u32;
        let ok = ReadFile(h, buf.as_mut_ptr().add(kept), (buf.len() - kept) as u32, &mut n, ptr::null_mut());
        if ok == 0 || n == 0 {
            break;
        }
        let len = kept + n as usize;
        let mut i = 0;
        while i + needle.len() <= len {
            if &buf[i..i + needle.len()] == needle {
                found = true;
                break;
            }
            i += 1;
        }
        if found {
            break;
        }
        kept = len.min(needle.len() - 1);
        ptr::copy(buf.as_ptr().add(len - kept), buf.as_mut_ptr(), kept);
    }
    CloseHandle(h);
    found
}

unsafe fn is_dowser_bypass_installed(dir: &[u16]) -> bool {
    let dowser = join_path(dir, b"Launcher\\dowser.exe");
    file_contains(dowser.as_ptr(), b"YESTER_DOWSER_BYPASS_V1")
}

/// Is this `glu32.dll` one of ours? Every version carries the name of its settings file.
unsafe fn is_our_dll(path: *const u16) -> bool {
    file_contains(path, b"yester_perf.ini")
}

/// Writes a file beside its place first, so that an interrupted copy never leaves half a file.
unsafe fn install_file(tmp: *const u16, dst: *const u16, data: &[u8]) -> bool {
    if write_file_all(tmp, data) && MoveFileExW(tmp, dst, MOVEFILE_REPLACE_EXISTING) != 0 {
        return true;
    }
    DeleteFileW(tmp);
    false
}

/// Replaces the Paradox Launcher, or brings it back. False when it could not be done; the
/// original file is never given up.
unsafe fn apply_dowser_setting(dir: &[u16], skip_launcher: bool) -> bool {
    let dowser = join_path(dir, b"Launcher\\dowser.exe");
    let bak = join_path(dir, b"Launcher\\dowser.exe.yester_bak");
    let tmp = join_path(dir, b"Launcher\\dowser.exe.tmp");
    let present = file_exists(dowser.as_ptr());
    let ours = present && is_dowser_bypass_installed(dir);
    if skip_launcher {
        if !present && !file_exists(bak.as_ptr()) {
            return true; // a version of the game without this launcher
        }
        // Anything that is not our replacement is Paradox's own file, perhaps a newer one after
        // a Steam update: that is what uninstalling must bring back.
        if present && !ours && MoveFileExW(dowser.as_ptr(), bak.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 {
            return false;
        }
        if install_file(tmp.as_ptr(), dowser.as_ptr(), EMBEDDED_DOWSER_BYPASS_EXE) {
            return true;
        }
        if !file_exists(dowser.as_ptr()) {
            MoveFileExW(bak.as_ptr(), dowser.as_ptr(), MOVEFILE_REPLACE_EXISTING);
        }
        return false;
    }
    if !file_exists(bak.as_ptr()) {
        return true;
    }
    if present && !ours {
        DeleteFileW(bak.as_ptr()); // Steam has already put the original back
        return true;
    }
    MoveFileExW(bak.as_ptr(), dowser.as_ptr(), MOVEFILE_REPLACE_EXISTING) != 0
}

#[derive(Copy, Clone, PartialEq)]
enum Applied {
    Yes,
    /// Everything but the replacement of the Paradox Launcher.
    WithoutLauncher,
    No,
}

unsafe fn apply_patch(dir: &[u16], cfg: &PatchConfig) -> Applied {
    let exe = join_path(dir, b"Prison Architect64.exe");
    if !file_exists(exe.as_ptr()) {
        return Applied::No;
    }
    let tmp = join_path(dir, b"glu32.dll.tmp");
    let dst = join_path(dir, b"glu32.dll");
    if file_exists(dst.as_ptr()) && !is_our_dll(dst.as_ptr()) {
        // Somebody else's file: keep it, uninstalling brings it back.
        let bak = join_path(dir, b"glu32.dll.yester_bak");
        if MoveFileExW(dst.as_ptr(), bak.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 {
            return Applied::No;
        }
    }
    if !install_file(tmp.as_ptr(), dst.as_ptr(), EMBEDDED_GLU32_DLL) {
        return Applied::No;
    }
    let mut ini = ABuf::<2048>::new();
    cfg.write_ini_bytes(&mut ini);
    let ini_path = join_path(dir, b"yester_perf.ini");
    if !write_file_all(ini_path.as_ptr(), ini.as_bytes()) {
        return Applied::No;
    }
    if apply_dowser_setting(dir, cfg.skip_launcher) { Applied::Yes } else { Applied::WithoutLauncher }
}

/// Removes everything of ours. False when something is still there, usually because the game runs.
unsafe fn revert_patch(dir: &[u16]) -> bool {
    let mut clean = true;
    let mut remove = |name: &[u8]| {
        let p = join_path(dir, name);
        if file_exists(p.as_ptr()) && DeleteFileW(p.as_ptr()) == 0 {
            clean = false;
        }
    };
    let dll = join_path(dir, b"glu32.dll");
    if is_our_dll(dll.as_ptr()) {
        remove(b"glu32.dll");
    }
    let files: [&[u8]; 10] = [
        b"glu32.dll.tmp",
        b"yester_perf.ini",
        b"yester_perf.log",
        b"yester_stats.csv",
        b"main.dat.yester_fast",
        b"sounds.dat.yester_fast",
        b"collectables.dat.yester_fast",
        b"main.dat.yester_fast.tmp",
        b"sounds.dat.yester_fast.tmp",
        b"collectables.dat.yester_fast.tmp",
    ];
    for f in files {
        remove(f);
    }
    let foreign = join_path(dir, b"glu32.dll.yester_bak");
    if file_exists(foreign.as_ptr()) && !file_exists(dll.as_ptr()) {
        clean &= MoveFileExW(foreign.as_ptr(), dll.as_ptr(), 0) != 0;
    }
    apply_dowser_setting(dir, false) && clean
}

// ============================================================================
// Control IDs & Global UI Handles
// ============================================================================

const ID_TYRS_LINK: usize = 101;
const ID_DIR_EDIT: usize = 102;
const ID_BROWSE: usize = 103;
const ID_REFRESH: usize = 104;
const ID_PRESET_REC: usize = 105;
const ID_PRESET_HEAP: usize = 107;
const ID_COPY_OPT: usize = 108;
const ID_APPLY: usize = 109;
const ID_REVERT: usize = 110;
const ID_VIEW_LOG: usize = 111;
const ID_OZONE_LINK: usize = 112;
const ID_OZONE_EXTRAS_LINK: usize = 113;

const ID_CB_BASE: usize = 200; // 17 checkboxes: 200..216
const ID_CB_SKIP_LAUNCHER: usize = 220;
const ID_CB_FAST_STARTUP: usize = 221;
const ID_COMBO_STARTUP: usize = 222;
const ID_COMBO_WORKERS: usize = 300;

static mut H_MAIN: Hwnd = ptr::null_mut();
static mut H_DIR_EDIT: Hwnd = ptr::null_mut();
static mut H_STATUS_LBL: Hwnd = ptr::null_mut();
static mut H_MSG_LBL: Hwnd = ptr::null_mut();
static mut H_APPLY_BTN: Hwnd = ptr::null_mut();
static mut H_CBS: [Hwnd; 17] = [ptr::null_mut(); 17];
static mut H_CB_SKIP_LAUNCHER: Hwnd = ptr::null_mut();
static mut H_CB_FAST_STARTUP: Hwnd = ptr::null_mut();
static mut H_COMBO_STARTUP: Hwnd = ptr::null_mut();
static mut H_WORKERS: Hwnd = ptr::null_mut();
static mut FONT_UI: Hfont = ptr::null_mut();
static mut FONT_TITLE: Hfont = ptr::null_mut();
static mut UNDER_WINE: bool = false;

const WORKER_VALUES: [u32; 9] = [0, 3, 4, 5, 6, 7, 8, 10, 12];

unsafe fn set_font(h: Hwnd, f: Hfont) {
    SendMessageW(h, WM_SETFONT, f as usize, 1);
}

unsafe fn get_dir_from_edit() -> WBuf<520> {
    let mut w = WBuf::<520>::new();
    let n = GetWindowTextW(H_DIR_EDIT, w.buf.as_mut_ptr(), 519);
    if n > 0 {
        w.len = n as usize;
        w.buf[w.len] = 0;
    }
    w
}

unsafe fn push_cfg_to_ui(cfg: &PatchConfig) {
    let flags = [
        cfg.proton_fast_heap,
        cfg.planning_dirty_fix,
        cfg.subsidence_cull,
        cfg.dlc9_overlay_cull,
        cfg.disable_dev_profiler,
        cfg.navgraph_fast_node,
        cfg.astar_cell_opt,
        cfg.astar_sparse_zero,
        cfg.world_grid_copy_opt,
        cfg.sort_order_cache,
        cfg.water_pipe_opt,
        cfg.lua_unpause_pacer,
        cfg.spatial_grid_opt,
        cfg.render_frustum_cull,
        cfg.navgraph_pacing,
        cfg.room_nearby_opt,
        cfg.multicore_simulation,
    ];
    for i in 0..17 {
        SendMessageW(
            H_CBS[i],
            BM_SETCHECK,
            if flags[i] { BST_CHECKED } else { BST_UNCHECKED },
            0,
        );
    }
    SendMessageW(
        H_CB_SKIP_LAUNCHER,
        BM_SETCHECK,
        if cfg.skip_launcher { BST_CHECKED } else { BST_UNCHECKED },
        0,
    );
    SendMessageW(
        H_CB_FAST_STARTUP,
        BM_SETCHECK,
        if cfg.fast_startup_cache { BST_CHECKED } else { BST_UNCHECKED },
        0,
    );
    // Combo order: 0 = Fast Main Menu (1), 1 = Skip to New Prison (2), 2 = Vanilla Attract (0)
    let sm_idx = match cfg.startup_mode {
        1 => 0usize,
        2 => 1usize,
        _ => 2usize,
    };
    SendMessageW(H_COMBO_STARTUP, CB_SETCURSEL, sm_idx, 0);
    let mut w_idx = 0usize;
    for (i, &val) in WORKER_VALUES.iter().enumerate() {
        if val == cfg.worker_threads {
            w_idx = i;
            break;
        }
    }
    SendMessageW(H_WORKERS, CB_SETCURSEL, w_idx, 0);
}

unsafe fn read_cfg_from_ui() -> PatchConfig {
    let chk = |i: usize| unsafe { SendMessageW(H_CBS[i], BM_GETCHECK, 0, 0) as usize == BST_CHECKED };
    let w_sel = SendMessageW(H_WORKERS, CB_GETCURSEL, 0, 0);
    let wt = if w_sel >= 0 && (w_sel as usize) < WORKER_VALUES.len() {
        WORKER_VALUES[w_sel as usize]
    } else {
        0
    };
    PatchConfig {
        proton_fast_heap: chk(0),
        planning_dirty_fix: chk(1),
        subsidence_cull: chk(2),
        dlc9_overlay_cull: chk(3),
        disable_dev_profiler: chk(4),
        navgraph_fast_node: chk(5),
        astar_cell_opt: chk(6),
        astar_sparse_zero: chk(7),
        world_grid_copy_opt: chk(8),
        sort_order_cache: chk(9),
        water_pipe_opt: chk(10),
        lua_unpause_pacer: chk(11),
        spatial_grid_opt: chk(12),
        render_frustum_cull: chk(13),
        navgraph_pacing: chk(14),
        room_nearby_opt: chk(15),
        multicore_simulation: chk(16),
        fast_startup_cache: SendMessageW(H_CB_FAST_STARTUP, BM_GETCHECK, 0, 0) as usize == BST_CHECKED,
        startup_mode: match SendMessageW(H_COMBO_STARTUP, CB_GETCURSEL, 0, 0) {
            0 => 1, // main_menu
            1 => 2, // new_prison
            _ => 0, // vanilla
        },
        skip_launcher: SendMessageW(H_CB_SKIP_LAUNCHER, BM_GETCHECK, 0, 0) as usize == BST_CHECKED,
        worker_threads: wt,
    }
}

unsafe fn refresh_status(load_ini: bool) {
    let dir = get_dir_from_edit();
    let exe = join_path(dir.as_slice(), b"Prison Architect64.exe");
    let dll = join_path(dir.as_slice(), b"glu32.dll");
    let found = file_exists(exe.as_ptr());
    let tyrs = if found { detect_tyrs_section(exe.as_ptr()) } else { false };
    let inst = is_our_dll(dll.as_ptr());
    let skip_l = if found { is_dowser_bypass_installed(dir.as_slice()) } else { false };

    EnableWindow(H_APPLY_BTN, if found { 1 } else { 0 });

    let mut st = WBuf::<512>::new();
    st.push_ascii(b"Prison Architect64.exe: ");
    st.push_ascii(if found { b"FOUND" } else { b"NOT FOUND (Click Browse)" });
    st.push_ascii(b"  |  Tyr's Patch: ");
    st.push_ascii(if tyrs {
        b"DETECTED (Compatible!)"
    } else {
        b"Not detected"
    });
    st.push_ascii(b"\r\nYester's DLL: ");
    st.push_ascii(if inst { b"INSTALLED" } else { b"Not installed" });
    st.push_ascii(b"  |  Skip Launcher: ");
    st.push_ascii(if skip_l { b"ACTIVE" } else { b"Off" });
    st.push_ascii(b"  |  Env: ");
    st.push_ascii(if UNDER_WINE {
        b"Wine / ProtonTricks"
    } else {
        b"Native Windows"
    });
    SetWindowTextW(H_STATUS_LBL, st.as_ptr());

    if load_ini && found {
        let mut cfg = PatchConfig::recommended();
        let ini_p = join_path(dir.as_slice(), b"yester_perf.ini");
        if file_exists(ini_p.as_ptr()) {
            load_ini_into_cfg(dir.as_slice(), &mut cfg);
            cfg.skip_launcher = skip_l;
        }
        push_cfg_to_ui(&cfg);
    }
}

unsafe fn copy_to_clipboard(hwnd: Hwnd, ascii: &[u8]) {
    if OpenClipboard(hwnd) == 0 {
        return;
    }
    EmptyClipboard();
    let bytes = (ascii.len() + 1) * 2;
    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if !hmem.is_null() {
        let p = GlobalLock(hmem) as *mut u16;
        if !p.is_null() {
            for (i, &b) in ascii.iter().enumerate() {
                *p.add(i) = b as u16;
            }
            *p.add(ascii.len()) = 0;
            GlobalUnlock(hmem);
            if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                GlobalFree(hmem);
            }
        } else {
            GlobalFree(hmem);
        }
    }
    CloseClipboard();
}

unsafe fn show_last_log(hwnd: Hwnd) {
    let dir = get_dir_from_edit();
    let p = join_path(dir.as_slice(), b"yester_perf.log");
    let title = w_lit::<64>(b"YestersOptimizedPrisonArchitect - Last Run Log");
    let h = CreateFileW(
        p.as_ptr(),
        GENERIC_READ,
        FILE_SHARE_READ,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        let msg = w_lit::<256>(b"No yester_perf.log found yet. Install the patch and start Prison Architect once to generate it!");
        MessageBoxW(hwnd, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let sz = GetFileSize(h, ptr::null_mut()).min(3800);
    let mut raw = [0u8; 3800];
    let mut n = 0u32;
    ReadFile(h, raw.as_mut_ptr(), sz, &mut n, ptr::null_mut());
    CloseHandle(h);
    let mut w = WBuf::<3900>::new();
    w.push_ascii(&raw[..n as usize]);
    MessageBoxW(hwnd, w.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if msg == WM_COMMAND {
        let id = wparam & 0xFFFF;
        match id {
            ID_TYRS_LINK | ID_OZONE_LINK | ID_OZONE_EXTRAS_LINK => {
                let op = w_lit::<16>(b"open");
                let url = w_lit::<128>(match id {
                    ID_TYRS_LINK => b"https://github.com/Tyr077/tyrs-prison-architect-community-patch" as &[u8],
                    ID_OZONE_LINK => b"https://steamcommunity.com/sharedfiles/filedetails/?id=2978340955",
                    _ => b"https://steamcommunity.com/sharedfiles/filedetails/?id=3147736039",
                });
                ShellExecuteW(hwnd, op.as_ptr(), url.as_ptr(), ptr::null(), ptr::null(), SW_SHOW);
            }
            ID_BROWSE => {
                let mut disp = [0u16; 260];
                let title = w_lit::<96>(b"Select your Prison Architect folder (containing Prison Architect64.exe)");
                let mut bi = BrowseInfoW {
                    hwnd_owner: hwnd,
                    pidl_root: ptr::null(),
                    psz_display_name: disp.as_mut_ptr(),
                    lpsz_title: title.as_ptr(),
                    ul_flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                    lpfn: ptr::null(),
                    l_param: 0,
                    i_image: 0,
                };
                let pidl = SHBrowseForFolderW(&mut bi);
                if !pidl.is_null() {
                    let mut picked = [0u16; 520];
                    if SHGetPathFromIDListW(pidl, picked.as_mut_ptr()) != 0 {
                        SetWindowTextW(H_DIR_EDIT, picked.as_ptr());
                        refresh_status(true);
                    }
                    CoTaskMemFree(pidl);
                }
            }
            ID_REFRESH => {
                refresh_status(true);
            }
            ID_PRESET_REC => {
                push_cfg_to_ui(&PatchConfig::recommended());
                let m = w_lit::<128>(b"Loaded Recommended preset (all core FPS fixes + Skip Launcher + Fast Startup Cache).");
                SetWindowTextW(H_MSG_LBL, m.as_ptr());
            }
            ID_PRESET_HEAP => {
                push_cfg_to_ui(&PatchConfig::heap_only());
                let m = w_lit::<128>(b"Loaded Proton Heap Only preset (fixes progressive Steam Deck/Proton lag only).");
                SetWindowTextW(H_MSG_LBL, m.as_ptr());
            }
            ID_COPY_OPT => {
                copy_to_clipboard(hwnd, b"WINEDLLOVERRIDES=\"glu32=n,b\" %command%");
                let m = w_lit::<128>(b"Copied Steam Launch Option to clipboard!");
                SetWindowTextW(H_MSG_LBL, m.as_ptr());
            }
            ID_APPLY => {
                let dir = get_dir_from_edit();
                let cfg = read_cfg_from_ui();
                let cap = w_lit::<64>(b"YestersOptimizedPrisonArchitect v3.4.1");
                let applied = apply_patch(dir.as_slice(), &cfg);
                if applied != Applied::No {
                    refresh_status(false);
                    let m = w_lit::<160>(if applied == Applied::Yes {
                        b"v3.4.1 is installed. The first start takes about 15 seconds longer, every start after that is faster." as &[u8]
                    } else {
                        b"v3.4.1 is installed, but the Paradox Launcher could not be replaced (is it running?). Everything else works."
                    });
                    SetWindowTextW(H_MSG_LBL, m.as_ptr());
                    let pop = if UNDER_WINE {
                        w_lit::<420>(b"YestersOptimizedPrisonArchitect v3.4.1 is installed.\r\n\r\nSteam Deck / Linux: the game's launch options in Steam must contain\r\nWINEDLLOVERRIDES=\"glu32=n,b\" %command%\r\n\r\nThe first start takes about 15 seconds longer, every start after that is faster.")
                    } else {
                        w_lit::<420>(b"YestersOptimizedPrisonArchitect v3.4.1 is installed.\r\n\r\nJust start Prison Architect from Steam as always.\r\n\r\nThe first start takes about 15 seconds longer, every start after that is faster.")
                    };
                    MessageBoxW(hwnd, pop.as_ptr(), cap.as_ptr(), MB_OK | MB_ICONINFORMATION);
                } else {
                    let err = w_lit::<200>(b"Failed to install patch! Close Prison Architect if it is running and check folder permissions.");
                    SetWindowTextW(H_MSG_LBL, err.as_ptr());
                    MessageBoxW(hwnd, err.as_ptr(), cap.as_ptr(), MB_OK | MB_ICONERROR);
                }
            }
            ID_REVERT => {
                let dir = get_dir_from_edit();
                let clean = revert_patch(dir.as_slice());
                refresh_status(false);
                let m = w_lit::<160>(if clean {
                    b"The patch is uninstalled. All original files are back in place." as &[u8]
                } else {
                    b"Some files could not be removed. Close Prison Architect and its launcher, then try again."
                });
                SetWindowTextW(H_MSG_LBL, m.as_ptr());
            }
            ID_VIEW_LOG => {
                show_last_log(hwnd);
            }
            _ => {}
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn cmdline_contains(hay: *const u16, needle: &[u8]) -> bool {
    if hay.is_null() {
        return false;
    }
    let mut i = 0usize;
    loop {
        if *hay.add(i) == 0 {
            return false;
        }
        let mut ok = true;
        for (j, &nb) in needle.iter().enumerate() {
            let mut c = *hay.add(i + j);
            if c == 0 {
                ok = false;
                break;
            }
            if c >= b'A' as u16 && c <= b'Z' as u16 {
                c += 32;
            }
            let mut n = nb as u16;
            if n >= b'A' as u16 && n <= b'Z' as u16 {
                n += 32;
            }
            if c != n {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
        i += 1;
    }
}

unsafe fn create_ctrl(
    inst: Hinstance,
    parent: Hwnd,
    cls: &[u8],
    text: &[u8],
    style: u32,
    ex: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
) -> Hwnd {
    let c = w_lit::<32>(cls);
    let t = w_lit::<256>(text);
    let hwnd = CreateWindowExW(
        ex,
        c.as_ptr(),
        t.as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id,
        inst,
        ptr::null_mut(),
    );
    set_font(hwnd, FONT_UI);
    hwnd
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WinMainCRTStartup() -> ! {
    UNDER_WINE = is_running_under_wine();
    CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED);

    // Optional silent CLI mode (--apply / --revert / --preset heap-only / --no-skip-launcher)
    let cmd = GetCommandLineW();
    if cmdline_contains(cmd, b"--apply") {
        let dir = auto_detect_game_dir();
        let mut cfg = if cmdline_contains(cmd, b"--preset heap") {
            PatchConfig::heap_only()
        } else {
            PatchConfig::recommended()
        };
        if cmdline_contains(cmd, b"--no-skip-launcher") {
            cfg.skip_launcher = false;
        } else if cmdline_contains(cmd, b"--skip-launcher") {
            cfg.skip_launcher = true;
        }
        let ok = apply_patch(dir.as_slice(), &cfg);
        ExitProcess(match ok {
            Applied::Yes => 0,
            Applied::No => 1,
            Applied::WithoutLauncher => 3,
        });
    }
    if cmdline_contains(cmd, b"--revert") {
        let dir = auto_detect_game_dir();
        ExitProcess(if revert_patch(dir.as_slice()) { 0 } else { 1 });
    }

    let inst = GetModuleHandleW(ptr::null());
    let cls_name = w_lit::<64>(b"YesterPAPerfPatcherWin32");
    let wc = WndClassExW {
        cb_size: core::mem::size_of::<WndClassExW>() as u32,
        style: 0,
        lpfn_wnd_proc: wnd_proc,
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: inst,
        h_icon: ptr::null_mut(),
        h_cursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
        hbr_background: GetSysColorBrush(COLOR_BTNFACE),
        lpsz_menu_name: ptr::null(),
        lpsz_class_name: cls_name.as_ptr(),
        h_icon_sm: ptr::null_mut(),
    };
    RegisterClassExW(&wc);

    let segoe = w_lit::<32>(b"Segoe UI");
    FONT_UI = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, segoe.as_ptr());
    if FONT_UI.is_null() {
        FONT_UI = GetStockObject(DEFAULT_GUI_FONT);
    }
    FONT_TITLE = CreateFontW(-20, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 0, 0, segoe.as_ptr());
    if FONT_TITLE.is_null() {
        FONT_TITLE = FONT_UI;
    }

    let title = w_lit::<96>(b"YestersOptimizedPrisonArchitect v3.4.1");
    let style = (WS_OVERLAPPEDWINDOW & !WS_THICKFRAME & !WS_MAXIMIZEBOX) | WS_VISIBLE;
    let hwnd = CreateWindowExW(
        0,
        cls_name.as_ptr(),
        title.as_ptr(),
        style,
        80,
        16,
        790,
        718,
        ptr::null_mut(),
        0,
        inst,
        ptr::null_mut(),
    );
    H_MAIN = hwnd;

    // Header
    let h_title = create_ctrl(inst, hwnd, b"STATIC", b"YestersOptimizedPrisonArchitect v3.4.1", 0, 0, 16, 12, 740, 28, 0);
    set_font(h_title, FONT_TITLE);
    create_ctrl(
        inst,
        hwnd,
        b"STATIC",
        b"Multi-Core Simulation, Smooth Movement && Instant Startup for Windows and Steam Deck / Proton",
        0,
        0,
        16,
        42,
        740,
        18,
        0,
    );

    // Recommended companions: they fix the game's bugs, this patch makes it fast
    create_ctrl(inst, hwnd, b"BUTTON", b"Recommended together with this patch", BS_GROUPBOX, 0, 16, 66, 744, 80, 0);
    create_ctrl(inst, hwnd, b"STATIC", b"They fix the game's bugs, this patch makes it fast. All of them work together.", 0, 0, 28, 86, 720, 18, 0);
    for (text, x, id) in [
        (b"Tyr's Community Patch (GitHub)" as &[u8], 28, ID_TYRS_LINK),
        (b"Ozone's Fixes All-In-One (Workshop)", 268, ID_OZONE_LINK),
        (b"Ozone's Extras Add-on (optional)", 508, ID_OZONE_EXTRAS_LINK),
    ] {
        create_ctrl(inst, hwnd, b"BUTTON", text, BS_PUSHBUTTON | WS_TABSTOP, 0, x, 108, 232, 28, id);
    }

    // Game Directory & Status
    create_ctrl(inst, hwnd, b"STATIC", b"Game Folder:", 0, 0, 16, 158, 85, 20, 0);
    H_DIR_EDIT = create_ctrl(inst, hwnd, b"EDIT", b"", ES_AUTOHSCROLL | WS_TABSTOP, WS_EX_CLIENTEDGE, 102, 155, 476, 24, ID_DIR_EDIT);
    create_ctrl(inst, hwnd, b"BUTTON", b"Browse...", BS_PUSHBUTTON | WS_TABSTOP, 0, 586, 154, 82, 26, ID_BROWSE);
    create_ctrl(inst, hwnd, b"BUTTON", b"Refresh", BS_PUSHBUTTON | WS_TABSTOP, 0, 676, 154, 84, 26, ID_REFRESH);

    H_STATUS_LBL = create_ctrl(inst, hwnd, b"STATIC", b"Scanning...", 0, 0, 16, 186, 744, 34, 0);

    // Presets
    create_ctrl(inst, hwnd, b"STATIC", b"Presets:", 0, 0, 16, 229, 56, 20, 0);
    create_ctrl(inst, hwnd, b"BUTTON", b"Recommended (All Core Fixes)", BS_PUSHBUTTON | WS_TABSTOP, 0, 76, 224, 210, 26, ID_PRESET_REC);
    create_ctrl(inst, hwnd, b"BUTTON", b"Proton Heap Only", BS_PUSHBUTTON | WS_TABSTOP, 0, 294, 224, 148, 26, ID_PRESET_HEAP);

    // Fast Launch & Instant Startup
    create_ctrl(inst, hwnd, b"BUTTON", b"Fast Launch && Instant Startup", BS_GROUPBOX, 0, 16, 256, 744, 72, 0);
    H_CB_SKIP_LAUNCHER = create_ctrl(
        inst,
        hwnd,
        b"BUTTON",
        b"Skip Paradox Launcher (Boot straight into game)",
        BS_AUTOCHECKBOX | WS_TABSTOP,
        0,
        28,
        276,
        354,
        20,
        ID_CB_SKIP_LAUNCHER,
    );
    H_CB_FAST_STARTUP = create_ctrl(
        inst,
        hwnd,
        b"BUTTON",
        b"Fast Startup ZIP Cache (-14.5s RAR decompression)",
        BS_AUTOCHECKBOX | WS_TABSTOP,
        0,
        398,
        276,
        354,
        20,
        ID_CB_FAST_STARTUP,
    );
    create_ctrl(inst, hwnd, b"STATIC", b"Startup Screen:", 0, 0, 28, 303, 96, 20, 0);
    H_COMBO_STARTUP = create_ctrl(
        inst,
        hwnd,
        b"COMBOBOX",
        b"",
        CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP,
        0,
        128,
        299,
        410,
        140,
        ID_COMBO_STARTUP,
    );
    for opt in [
        b"Fast Main Menu (Instant base Main Menu, -10s!)" as &[u8],
        b"Skip to New Prison (Straight into blank prison, -10s)",
        b"Vanilla Attract Screen (Loads 400x160 premade prison, +10s)",
    ] {
        let s = w_lit::<96>(opt);
        SendMessageW(H_COMBO_STARTUP, CB_ADDSTRING, 0, s.as_ptr() as isize);
    }

    // Core Performance Patches (2 columns)
    create_ctrl(inst, hwnd, b"BUTTON", b"Core Engine && Steam Deck / Proton Optimizations", BS_GROUPBOX, 0, 16, 334, 744, 220, 0);

    let labels: [&[u8]; 17] = [
        b"Proton/Steam Deck O(1) Fast Heap (auto-skips on Win)",
        b"PlanningTool Dirty-Flag + Empty-Map Skip",
        b"Subsidence Extra Effects Empty-Map Skip",
        b"DLC 9 Overlay Empty-Map Skip (-4.2% CPU)",
        b"Disable Dev Profiler + 50k/tick World::Update Skip",
        b"Fast Branchless A* NavGraph::GetNode",
        b"LTCG-Safe Zero-Frame A* Cell Lookup",
        b"AVX2/SSE2 Deferred A* 5MB Sparse-Zero (-8% CPU)",
        b"World::Update Conditional-Store Grid Snapshot",
        b"L2-Resident WorldObject Sort-Order Cache",
        b"WaterSystem Active-Pipe List + WaterLeaks Skip",
        b"Pause-Aware Game.Time() + Smooth Load-In Lua Pacer",
        b"Worker SpatialCell 8-Ptr SWAR Reset",
        b"Early Frustum Cull (Shadows+ObjList+Sort)",
        b"Smart NavGraph Scan Pacing (-20% CPU / Smooth Load)",
        b"O(1) Room/Nearby + Fast Loading of Large Prisons",
        b"Multi-Core Simulation + Smooth Movement (v3.4.1)",
    ];
    for i in 0..17 {
        // Two columns of eight, the last one below the first column.
        let col = if i < 8 || i == 16 { 0 } else { 1 };
        let row = if i < 8 { i } else { i - 8 };
        let x = if col == 0 { 28 } else { 398 };
        let y = 354 + (row as i32) * 22;
        H_CBS[i] = create_ctrl(
            inst,
            hwnd,
            b"BUTTON",
            labels[i],
            BS_AUTOCHECKBOX | WS_TABSTOP,
            0,
            x,
            y,
            354,
            20,
            ID_CB_BASE + i,
        );
    }

    // Worker threads, beside the startup screen
    create_ctrl(inst, hwnd, b"STATIC", b"Workers:", 0, 0, 552, 303, 58, 20, 0);
    H_WORKERS = create_ctrl(inst, hwnd, b"COMBOBOX", b"", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, 0, 612, 299, 138, 180, ID_COMBO_WORKERS);
    for opt in [
        b"Auto (Recommended)" as &[u8],
        b"3 (Vanilla)",
        b"4 threads",
        b"5 threads",
        b"6 threads",
        b"7 threads",
        b"8 threads",
        b"10 threads",
        b"12 threads",
    ] {
        let s = w_lit::<32>(opt);
        SendMessageW(H_WORKERS, CB_ADDSTRING, 0, s.as_ptr() as isize);
    }

    // Launch Option Box
    let lo_title = if UNDER_WINE {
        b"Steam Deck / Proton Setup (Paste in Steam -> Properties -> Launch Options)" as &[u8]
    } else {
        b"Windows Setup (No Steam Launch Option Needed on Native Windows!)"
    };
    create_ctrl(inst, hwnd, b"BUTTON", lo_title, BS_GROUPBOX, 0, 16, 560, 744, 52, 0);
    create_ctrl(
        inst,
        hwnd,
        b"EDIT",
        b"WINEDLLOVERRIDES=\"glu32=n,b\" %command%",
        ES_READONLY | ES_AUTOHSCROLL,
        WS_EX_CLIENTEDGE,
        28,
        580,
        540,
        24,
        0,
    );
    create_ctrl(inst, hwnd, b"BUTTON", b"Copy Launch Option", BS_PUSHBUTTON | WS_TABSTOP, 0, 578, 579, 170, 26, ID_COPY_OPT);

    // Action Buttons
    H_APPLY_BTN = create_ctrl(
        inst,
        hwnd,
        b"BUTTON",
        b"Install",
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        0,
        16,
        622,
        220,
        32,
        ID_APPLY,
    );
    create_ctrl(inst, hwnd, b"BUTTON", b"Uninstall", BS_PUSHBUTTON | WS_TABSTOP, 0, 248, 622, 160, 32, ID_REVERT);
    create_ctrl(inst, hwnd, b"BUTTON", b"View Last Run Log", BS_PUSHBUTTON | WS_TABSTOP, 0, 420, 622, 160, 32, ID_VIEW_LOG);

    H_MSG_LBL = create_ctrl(inst, hwnd, b"STATIC", b"Ready. Click Install. The recommended options are already chosen.", 0, 0, 16, 660, 744, 20, 0);

    // Auto-detect game folder & populate UI
    let detected = auto_detect_game_dir();
    SetWindowTextW(H_DIR_EDIT, detected.as_ptr());
    push_cfg_to_ui(&PatchConfig::recommended());
    refresh_status(true);

    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);

    let mut msg: Msg = core::mem::zeroed();
    while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    ExitProcess(0);
}
