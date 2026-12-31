//! Faster `GetNearbyObjects` for mod scripts.
//!
//! For every object it returns, the game builds a script handle: it registers all properties
//! and methods of the object and compiles two Lua functions from source text. It did so on
//! every call, even when the script already had a handle for the same object. A script that
//! asks for all guards in a large prison built about 1,700 handles each time, which took more
//! than half of a simulation step.
//!
//! A handle is a global table named after the type, index and unique id of the object, and it
//! reads everything through getters. Building it again gives the same table. So an existing
//! handle is reused here. It is built again when the script does not have it, when the type or
//! the number of properties changed, and after 8 game hours as a safety net. That moment differs
//! from object to object. With one moment for all (and every 30 minutes) a large prison built
//! 1,700 handles in a single step, which then took up to a second instead of 0.2 seconds.
//!
//! Building a handle for the first time was slow as well (about 4 ms). For every property with
//! a dot in its name (`Pos.x`) the game wrote the source text of two Lua functions, with the
//! name of the object in it, and compiled it. `handlers.rs` has the same two functions with the
//! name as a variable. They are compiled once per kind of property; an object only gets its
//! own copy with its name filled in.

use super::*;

#[path = "handlers.rs"]
mod handlers;

const CALL_SITE: usize = 0x46ACE4;
const POINTER_SLOT: usize = 0x46B6D8; // unused padding between two functions
const LUA_REGISTRY: i32 = -10000;
const LUA_GLOBALS: i32 = -10002;
const LUA_TABLE: i32 = 5;
const LUA_FUNCTION: i32 = 6;

type FnExpose = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, *const c_void);
type FnGetField = unsafe extern "C" fn(*mut c_void, i32, *const u8);

#[derive(Copy, Clone, PartialEq)]
#[repr(C)]
struct Handle {
    script: usize, // global state of the Lua instance
    object: u64,
    properties: u32,
    kind: u16,
    period: u16,
}

const HANDLE_SLOTS: usize = 1 << 20;
const REBUILD_MINUTES: u32 = 480;
static mut HANDLES: *mut Handle = ptr::null_mut();
pub static mut BUILT: u32 = 0;
pub static mut REUSED: u32 = 0;
/// Property handlers made from the shared code, and those left to the original code.
pub static mut SHARED: u32 = 0;
pub static mut UNSHARED: u32 = 0;
static ORIG_HANDLERS: AtomicUsize = AtomicUsize::new(0);

unsafe fn rd<T: Copy>(address: usize) -> T {
    ptr::read_unaligned(address as *const T)
}

/// Does the script have a global table with this name?
unsafe fn handle_exists(lua: *mut c_void, name: usize) -> bool {
    let text = if rd::<usize>(name + 0x18) >= 16 { rd::<usize>(name) } else { name };
    let base = EXE_BASE.load(Ordering::Relaxed);
    let get_field: FnGetField = core::mem::transmute(base + 0x7FE570);
    get_field(lua, LUA_GLOBALS, text as *const u8);
    let top = (lua as usize + 0x10) as *mut usize;
    *top -= 16;
    rd::<i32>(*top + 8) == LUA_TABLE
}

unsafe extern "C" fn hook_expose(
    object: *mut c_void,
    lua: *mut c_void,
    name: *const c_void,
    parent: *const c_void,
) {
    let address = object as usize;
    let app: usize = rd(EXE_BASE.load(Ordering::Relaxed) + 0xD57900);
    let minutes: f64 = rd(rd::<usize>(app + 0x198) + 0x80);
    let (script, id): (usize, u64) = (rd(lua as usize + 0x20), rd(address + 0x38));
    let index = hash_u64(id ^ (script as u64).rotate_left(23));
    let wanted = Handle {
        script,
        object: id,
        properties: rd(address + 0x1C),
        kind: rd::<u32>(address + 0x40) as u16,
        period: ((minutes as u32).wrapping_add((index >> 20) as u32 % REBUILD_MINUTES) / REBUILD_MINUTES) as u16,
    };
    let slot = HANDLES.add(index & (HANDLE_SLOTS - 1));
    if *slot == wanted && handle_exists(lua, name as usize) {
        REUSED += 1;
        return;
    }
    let expose: FnExpose = core::mem::transmute(rd::<usize>(rd::<usize>(address) + 0xE0));
    expose(object, lua, name, parent);
    *slot = wanted;
    BUILT += 1;
}

type FnHandlers = unsafe extern "C" fn(
    *mut c_void, *const c_void, *const c_void, *const c_void, *const c_void, *const c_void, *const c_void,
);

unsafe fn text<'a>(string: *const c_void) -> &'a [u8] {
    let s = string as usize;
    let data = if rd::<usize>(s + 0x18) >= 16 { rd::<usize>(s) } else { s };
    core::slice::from_raw_parts(data as *const u8, rd(s + 0x10))
}

/// The game's own Lua functions, for one script.
struct Lua {
    state: *mut c_void,
    base: usize,
}

impl Lua {
    unsafe fn top(&self) -> usize {
        rd(self.state as usize + 0x10)
    }
    /// Type of the topmost value.
    unsafe fn kind(&self) -> i32 {
        rd(self.top() - 8)
    }
    unsafe fn count(&self) -> i32 {
        ((self.top() - rd::<usize>(self.state as usize + 0x18)) >> 4) as i32
    }
    unsafe fn set_count(&self, count: i32) {
        let f: unsafe extern "C" fn(*mut c_void, i32) = core::mem::transmute(self.base + 0x7FDFF0);
        f(self.state, count);
    }
    unsafe fn reserve(&self, slots: i32) -> bool {
        let f: unsafe extern "C" fn(*mut c_void, i32) -> i32 = core::mem::transmute(self.base + 0x7FDF00);
        f(self.state, slots) != 0
    }
    /// `name` ends with a zero byte.
    unsafe fn get_field(&self, index: i32, name: *const u8) {
        let f: FnGetField = core::mem::transmute(self.base + 0x7FE570);
        f(self.state, index, name);
    }
    unsafe fn set_field(&self, index: i32, name: *const u8) {
        let f: FnGetField = core::mem::transmute(self.base + 0x7FE750);
        f(self.state, index, name);
    }
    unsafe fn push_text(&self, value: &[u8]) {
        let f: unsafe extern "C" fn(*mut c_void, *const u8, usize) = core::mem::transmute(self.base + 0x7FE3E0);
        f(self.state, value.as_ptr(), value.len());
    }
    unsafe fn push_globals(&self) {
        let find: unsafe extern "C" fn(*mut c_void, i32) -> *const [usize; 2] =
            core::mem::transmute(self.base + 0x7FDE50);
        let value = *find(self.state, LUA_GLOBALS);
        let top = self.top();
        *(top as *mut [usize; 2]) = value;
        *((self.state as usize + 0x10) as *mut usize) = top + 16;
    }
    unsafe fn load(&self, code: &[u8]) -> bool {
        let f: unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8) -> i32 =
            core::mem::transmute(self.base + 0x800720);
        f(self.state, code.as_ptr(), code.len(), b"=property handlers\0".as_ptr()) == 0
    }
    unsafe fn call(&self, arguments: i32, results: i32) -> bool {
        let f: unsafe extern "C" fn(*mut c_void, i32, i32, i32) -> i32 =
            core::mem::transmute(self.base + 0x7FEAD0);
        f(self.state, arguments, results, 0) == 0
    }
}

/// Gives a property table its `__index` and `__newindex` without compiling anything.
/// Leaves the Lua stack as it was. On `false` nothing has been changed.
unsafe fn share_handlers(lua: &Lua, parent: &[u8], names: &handlers::Names) -> bool {
    let mut path = handlers::Path::new();
    if !path.split(parent) || !names.valid() || !lua.reserve(16) {
        return false;
    }
    let start = lua.count();
    let done = 'work: {
        // The table the original source text would write to.
        for i in 0..path.depth {
            lua.get_field(if i == 0 { LUA_GLOBALS } else { -1 }, path.part(i).as_ptr());
            if lua.kind() != LUA_TABLE {
                break 'work false;
            }
        }
        let mut meta = handlers::Text::<96>::new();
        meta.push(names.meta);
        meta.push(b"\0");
        lua.get_field(-1, meta.bytes().as_ptr());
        if lua.kind() != LUA_TABLE {
            break 'work false;
        }
        let mut key = handlers::Text::<512>::new();
        names.key(path.depth, &mut key);
        lua.get_field(LUA_REGISTRY, key.bytes().as_ptr());
        if lua.kind() != LUA_FUNCTION {
            lua.set_count(lua.count() - 1);
            let mut code = handlers::Text::<4096>::new();
            names.code(path.depth, &mut code);
            if code.full || !lua.load(code.bytes()) {
                break 'work false;
            }
            lua.set_field(LUA_REGISTRY, key.bytes().as_ptr());
            lua.get_field(LUA_REGISTRY, key.bytes().as_ptr());
            if lua.kind() != LUA_FUNCTION {
                break 'work false;
            }
        }
        lua.push_globals();
        for i in 0..path.depth {
            let part = path.part(i);
            lua.push_text(&part[..part.len() - 1]);
        }
        if !lua.call(1 + path.depth as i32, 2) {
            break 'work false;
        }
        lua.set_field(-3, b"__newindex\0".as_ptr());
        lua.set_field(-2, b"__index\0".as_ptr());
        true
    };
    lua.set_count(start);
    done
}

unsafe extern "C" fn hook_handlers(
    table: *mut c_void,
    parent: *const c_void,
    meta_table: *const c_void,
    meta: *const c_void,
    getters: *const c_void,
    setters: *const c_void,
    func_getters: *const c_void,
) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let lua = Lua { state: rd(meta_table as usize), base };
    let functions = text(func_getters);
    let names = handlers::Names {
        meta: text(meta),
        getters: text(getters),
        setters: text(setters),
        functions: if functions.is_empty() { b"UNUSED" } else { functions },
    };
    if share_handlers(&lua, text(parent), &names) {
        SHARED += 1;
        let set_meta: unsafe extern "C" fn(*mut c_void, *const c_void) = core::mem::transmute(base + 0x4590E0);
        set_meta(table, meta_table);
    } else {
        UNSHARED += 1;
        let original: FnHandlers = core::mem::transmute(ORIG_HANDLERS.load(Ordering::Relaxed));
        original(table, parent, meta_table, meta, getters, setters, func_getters);
    }
}

unsafe fn install_handlers(base: usize, log: &mut LogBuf) {
    let known = check_bytes(base + 0x7FDF00, &[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x20])
        && check_bytes(base + 0x7FDFF0, &[0x85, 0xD2, 0x78, 0x42, 0x4C, 0x63, 0xC2])
        && check_bytes(base + 0x7FDE50, &[0x85, 0xD2, 0x7E, 0x1F, 0x8D, 0x42, 0xFF])
        && check_bytes(base + 0x7FE570, &[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x30])
        && check_bytes(base + 0x4590E0, &[0x40, 0x57, 0x48, 0x83, 0xEC, 0x50, 0x48, 0xC7, 0x44, 0x24, 0x20]);
    let hooked = known
        && sim::detour(
            base + 0x45B0E0,
            &[0x4C, 0x89, 0x4C, 0x24, 0x20, 0x4C, 0x89, 0x44, 0x24, 0x18, 0x48, 0x89, 0x54, 0x24, 0x10],
            hook_handlers as *const () as usize,
            &ORIG_HANDLERS,
        ) != 0;
    log.push_bytes(if hooked {
        b"[OK]   script_shared_handlers: property handlers are compiled once\n"
    } else {
        b"[SKIP] script_shared_handlers: signature mismatch\n"
    });
}

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if CFG.script_shared_handlers {
        install_handlers(base, log);
    }
    if !CFG.script_handle_cache {
        return;
    }
    // mov rax,[rbx]; lea r9,..; lea r8,..; mov rdx,rdi; mov rcx,rbx; call [rax+0xE0]
    let call = [
        0x48, 0x8B, 0x03, 0x4C, 0x8D, 0x4D, 0xC7, 0x4C, 0x8D, 0x44, 0x24, 0x20, 0x48, 0x8B, 0xD7,
        0x48, 0x8B, 0xCB, 0xFF, 0x90, 0xE0, 0x00, 0x00, 0x00,
    ];
    let get_field = [0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x30];
    let mut installed = false;
    if check_bytes(base + CALL_SITE - 18, &call)
        && check_bytes(base + 0x7FE570, &get_field)
        && check_bytes(base + POINTER_SLOT, &[0xCC; 8])
    {
        HANDLES = VirtualAlloc(
            ptr::null_mut(),
            HANDLE_SLOTS * core::mem::size_of::<Handle>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut Handle;
        let hook = (hook_expose as *const () as u64).to_le_bytes();
        if !HANDLES.is_null() && write_code_bytes(base + POINTER_SLOT, &hook) {
            // call [rip+distance] has the same length as the original call
            let distance = (POINTER_SLOT as i32 - (CALL_SITE as i32 + 6)).to_le_bytes();
            let mut patch = [0xFF, 0x15, 0, 0, 0, 0];
            patch[2..].copy_from_slice(&distance);
            installed = write_code_bytes(base + CALL_SITE, &patch);
        }
    }
    log.push_bytes(if installed {
        b"[OK]   script_handle_cache: GetNearbyObjects reuses script handles\n"
    } else {
        b"[SKIP] script_handle_cache: signature mismatch\n"
    });
}
