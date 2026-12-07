//! Function names, from `dbghelp` of System32, loaded only when the sampler runs. This executable's
//! come from its `.pdb`, which must lie beside it; Windows' libraries give their exported names.
//! Nothing is fetched: the search path is the executable's folder.

use std::collections::{HashMap, HashSet};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::Debug::SYMBOL_INFO;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

use super::modules::{Kind, Module, Modules};

type SetOptions = unsafe extern "system" fn(u32) -> u32;
type Initialize = unsafe extern "system" fn(HANDLE, *const u16, i32) -> i32;
type LoadModule = unsafe extern "system" fn(HANDLE, HANDLE, *const u16, *const u16, u64, u32, *const u8, u32) -> u64;
type FromAddr = unsafe extern "system" fn(HANDLE, u64, *mut u64, *mut SYMBOL_INFO) -> i32;

const UNDNAME: u32 = 0x2;
const DEFERRED_LOADS: u32 = 0x4;
/// Bytes of a name, at most.
const NAME: usize = 1024;

#[repr(C)]
struct Info {
    info: SYMBOL_INFO,
    more: [u8; NAME],
}

/// A session of `dbghelp`'s of our own (not the process handle, which Rust's backtraces use).
const SESSION: HANDLE = 0x5649_4350 as HANDLE;

pub(super) struct Symbols {
    api: Option<(LoadModule, FromAddr)>,
    loaded: HashSet<u64>,
    known: HashMap<u64, Option<String>>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn open() -> Option<(LoadModule, FromAddr)> {
    let folder = std::env::current_exe().ok()?.parent()?.to_string_lossy().into_owned();
    // SAFETY: Windows' own library, from System32; the functions are asked for by their names and
    // given their documented signatures.
    unsafe {
        let library = LoadLibraryExW(wide("dbghelp.dll").as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if library.is_null() {
            return None;
        }
        let set: SetOptions = std::mem::transmute(GetProcAddress(library, c"SymSetOptions".as_ptr().cast())?);
        let initialize: Initialize = std::mem::transmute(GetProcAddress(library, c"SymInitializeW".as_ptr().cast())?);
        let load: LoadModule = std::mem::transmute(GetProcAddress(library, c"SymLoadModuleExW".as_ptr().cast())?);
        let from: FromAddr = std::mem::transmute(GetProcAddress(library, c"SymFromAddr".as_ptr().cast())?);
        set(UNDNAME | DEFERRED_LOADS);
        // (Fails when the session is already open, in the tests: it is used all the same.)
        initialize(SESSION, wide(&folder).as_ptr(), 0);
        Some((load, from))
    }
}

impl Symbols {
    pub(super) fn new() -> Symbols {
        Symbols { api: open(), loaded: HashSet::new(), known: HashMap::new() }
    }

    /// The name of the function at `rva` of the module whose file is `path`, loaded at `base`.
    /// `begins`: only a name that begins at `rva` will do.
    pub(super) fn at(&mut self, path: &str, base: u64, size: u32, rva: u32, begins: bool) -> Option<String> {
        let (load, from) = self.api?;
        let address = base + u64::from(rva);
        if let Some(name) = self.known.get(&address) {
            return name.clone();
        }
        if self.loaded.insert(base) {
            // SAFETY: a session of ours; a NUL-terminated path.
            unsafe { load(SESSION, std::ptr::null_mut(), wide(path).as_ptr(), std::ptr::null(), base, size, std::ptr::null(), 0) };
        }
        // SAFETY: plain data, sized as the call asks, with room for the name after it.
        let name = unsafe {
            let mut s: Info = std::mem::zeroed();
            s.info.SizeOfStruct = size_of::<SYMBOL_INFO>() as u32;
            s.info.MaxNameLen = NAME as u32;
            let mut past = 0u64;
            let info = (&raw mut s).cast::<SYMBOL_INFO>();
            (from(SESSION, address, &mut past, info) != 0 && (!begins || past == 0)).then(|| {
                let len = ((*info).NameLen as usize).min(NAME);
                let text = std::slice::from_raw_parts((&raw const (*info).Name).cast::<u8>(), len);
                tidy(&String::from_utf8_lossy(text))
            })
        };
        self.known.insert(address, name.clone());
        name
    }

    pub(super) fn name(&mut self, module: &Module, rva: u32) -> Option<String> {
        if !matches!(module.kind, Kind::Ours | Kind::Named) {
            return None;
        }
        // A library of Windows' has its exports alone: inside any other function the nearest export
        // before it would be given, which is another's name.
        self.at(&module.path, module.base, module.size, rva, module.kind == Kind::Named)
    }

    /// Whether this executable's functions get their names, said once at the start.
    pub(super) fn check(&mut self, modules: &Modules) -> String {
        let Some(own) = modules.all.iter().find(|m| m.kind == Kind::Ours) else {
            return "no".to_owned();
        };
        let here = (open as *const () as u64).wrapping_sub(own.base) as u32;
        let (path, base, size) = (own.path.clone(), own.base, own.size);
        match self.at(&path, base, size, here, false) {
            Some(name) if name.contains("open") => "yes".to_owned(),
            _ => "NO (put vigilante.pdb beside vigilante.exe); addresses are shown instead".to_owned(),
        }
    }
}

/// A symbol as read: Rust's hashes, generics and old-style escapes taken out.
pub(super) fn tidy(name: &str) -> String {
    let name = legacy(name).unwrap_or_else(|| name.to_owned());
    let mut out = String::with_capacity(name.len());
    let mut depth = 0usize;
    for c in name.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    // (A name wholly in angle brackets, `<T as Trait>::method`, would lose its subject.)
    if out.starts_with("::") || out.is_empty() {
        out = name.clone();
    }
    if let Some(at) = out.rfind("::h")
        && out[at + 3..].len() == 16
        && out[at + 3..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        out.truncate(at);
    }
    out
}

/// `_ZN3foo3barE` as `foo::bar`.
fn legacy(name: &str) -> Option<String> {
    let mut rest = name.strip_prefix("_ZN")?;
    let mut parts = Vec::new();
    while !rest.starts_with('E') {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let len: usize = rest.get(..digits)?.parse().ok()?;
        let part = rest.get(digits..digits + len)?;
        parts.push(part.replace("..", "::").replace("$LT$", "<").replace("$GT$", ">").replace("$u20$", " "));
        rest = rest.get(digits + len..)?;
    }
    Some(parts.join("::"))
}
