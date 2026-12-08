//! The PC's graphics adapters as the run and the launcher both see them: whether
//! Windows calls each one hardware or virtual, which one a choice means, which
//! one is used when nothing is chosen, and NVIDIA's driver number.
//!
//! A virtual display adapter can carry the real card's name, vendor and memory,
//! so only Windows' own adapter type tells them apart. The name never does.

use std::ops::Range;

pub const NVIDIA: u32 = 0x10DE;

/// NVIDIA drivers (`61647` is 616.47) whose shader compiler runs out of memory on one
/// replacement shader (#249, `shader_replace`); the launcher names the same range.
pub const NVIDIA_COMPILER_OOM: Range<u32> = 61600..62100;

/// NVIDIA's own number (`62147` for 621.47) from the driver version Windows reports
/// (32.0.16.2147, packed in 64 bits as `CheckInterfaceSupport` gives it). `None` for no version.
pub fn nvidia_driver(umd: u64) -> Option<u32> {
    let (c, d) = (((umd >> 16) & 0xFFFF) as u32, (umd & 0xFFFF) as u32);
    let n = (c % 10) * 10_000 + d;
    (umd != 0 && n != 0).then_some(n)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hardware,
    /// Why Windows calls it that.
    Virtual(&'static str),
    /// Windows did not say; the reason.
    Unknown(&'static str),
}

impl Kind {
    /// What follows the name in the launcher's list: nothing when Windows did not say.
    pub fn suffix(self) -> &'static str {
        match self {
            Kind::Hardware => " (hardware)",
            Kind::Virtual(_) => " (virtual)",
            Kind::Unknown(_) => "",
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Kind::Hardware => "a device of its own",
            Kind::Virtual(why) | Kind::Unknown(why) => why,
        }
    }
}

/// From DXGI's software flag and the bits of `D3DKMT_ADAPTERTYPE` (`None`: not answered).
pub fn classify(dxgi_software: bool, kmt: Option<u32>) -> Kind {
    const SOFTWARE_DEVICE: u32 = 1 << 2;
    const INDIRECT_DISPLAY: u32 = 1 << 6;
    const PARAVIRTUALIZED: u32 = 1 << 7;
    match kmt {
        _ if dxgi_software => Kind::Virtual("DXGI calls it a software adapter"),
        Some(t) if t & SOFTWARE_DEVICE != 0 => Kind::Virtual("a software device"),
        Some(t) if t & INDIRECT_DISPLAY != 0 => Kind::Virtual("an indirect (virtual) display device"),
        Some(t) if t & PARAVIRTUALIZED != 0 => Kind::Virtual("a virtual machine's view of a card"),
        Some(_) => Kind::Hardware,
        None => Kind::Unknown("Windows gave no adapter type"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub vendor: u32,
    /// The card's own memory.
    pub memory_mib: Option<u64>,
    /// The driver version as `CheckInterfaceSupport` packs it.
    pub driver: Option<u64>,
    pub kind: Kind,
    /// Bus, device, function: two entries with the same one are the same physical card.
    pub pci: Option<[u32; 3]>,
    /// Place in Windows' high-performance order (0 first).
    pub preference: usize,
}

impl Adapter {
    pub fn new(name: &str, vendor: u32, kind: Kind) -> Adapter {
        Adapter { name: name.to_owned(), vendor, memory_mib: None, driver: None, kind, pci: None, preference: 0 }
    }
}

/// The order a choice looks through the adapters: as listed, but with the virtual ones
/// last when some adapter is known to be hardware.
fn hardware_first(kinds: &[Kind]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..kinds.len()).collect();
    if kinds.contains(&Kind::Hardware) {
        order.sort_by_key(|&i| matches!(kinds[i], Kind::Virtual(_)));
    }
    order
}

/// What each adapter is called, in the list's order: its name, and from the second of a
/// name on, its number among them (`NVIDIA GeForce RTX 5070 [2]`), the hardware ones first.
/// This is what is saved and passed in `VIGILANTE_GPU`.
pub fn keys(adapters: &[Adapter]) -> Vec<String> {
    let kinds: Vec<Kind> = adapters.iter().map(|a| a.kind).collect();
    let order = hardware_first(&kinds);
    let mut keys = vec![String::new(); adapters.len()];
    for (at, &i) in order.iter().enumerate() {
        let name = &adapters[i].name;
        let n = order[..at].iter().filter(|&&j| adapters[j].name == *name).count() + 1;
        keys[i] = if n == 1 { name.clone() } else { format!("{name} [{n}]") };
    }
    keys
}

fn numbered(want: &str) -> (&str, usize) {
    want.strip_suffix(']')
        .and_then(|s| s.rsplit_once(" ["))
        .and_then(|(name, n)| Some((name, n.parse().ok().filter(|&n| n > 0)?)))
        .unwrap_or((want, 1))
}

/// The adapter a choice means: `nvidia`, `amd` or `intel` (by vendor), `#2` (the place in the
/// list, from 1), or a part of the name, optionally with the number [`keys`] gives. `None` for
/// no choice, or none that matches.
pub fn select(want: &str, adapters: &[Adapter]) -> Option<usize> {
    let want = want.trim().to_ascii_lowercase();
    if want.is_empty() || want == "auto" {
        return None;
    }
    if let Some(place) = want.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
        return place.checked_sub(1).filter(|&i| i < adapters.len());
    }
    let (text, n) = numbered(&want);
    let kinds: Vec<Kind> = adapters.iter().map(|a| a.kind).collect();
    let matching: Vec<usize> = hardware_first(&kinds)
        .into_iter()
        .filter(|&i| match text {
            "nvidia" => adapters[i].vendor == NVIDIA,
            "amd" => adapters[i].vendor == 0x1002,
            "intel" => adapters[i].vendor == 0x8086,
            text => adapters[i].name.to_ascii_lowercase().contains(text),
        })
        .collect();
    matching.get(n - 1).or_else(|| matching.first()).copied()
}

/// The adapter used when none is chosen: Windows' high-performance one, unless that one is
/// virtual and a hardware one exists.
pub fn automatic(adapters: &[Adapter]) -> Option<usize> {
    let mut order: Vec<usize> = (0..adapters.len()).collect();
    order.sort_by_key(|&i| adapters[i].preference);
    let first = *order.first()?;
    if matches!(adapters[first].kind, Kind::Virtual(_)) {
        return Some(order.into_iter().find(|&i| adapters[i].kind == Kind::Hardware).unwrap_or(first));
    }
    Some(first)
}

#[cfg(windows)]
pub use query::list;
#[cfg(windows)]
pub(crate) use query::handles;

#[cfg(windows)]
mod query {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIDevice, IDXGIFactory6,
    };
    use windows::core::Interface;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

    use super::{Adapter, classify};

    const ADAPTER_ADDRESS: u32 = 6;
    const ADAPTER_TYPE: u32 = 15;

    #[repr(C)]
    struct Open {
        luid: [u32; 2],
        handle: u32,
    }
    #[repr(C)]
    struct Query {
        handle: u32,
        kind: u32,
        data: *mut std::ffi::c_void,
        size: u32,
    }

    /// The adapter type bits and the PCI address, from the kernel's own record of the adapter.
    /// Looked up by name: a Windows layer without these calls simply gives no answer.
    fn kernel(luid: [u32; 2]) -> (Option<u32>, Option<[u32; 3]>) {
        let name: Vec<u16> = "gdi32.dll\0".encode_utf16().collect();
        // SAFETY: the three documented calls with their structures; the handle is closed here.
        unsafe {
            let module = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return (None, None);
            }
            let (Some(open), Some(query), Some(close)) = (
                GetProcAddress(module, c"D3DKMTOpenAdapterFromLuid".as_ptr().cast()),
                GetProcAddress(module, c"D3DKMTQueryAdapterInfo".as_ptr().cast()),
                GetProcAddress(module, c"D3DKMTCloseAdapter".as_ptr().cast()),
            ) else {
                return (None, None);
            };
            let open: unsafe extern "system" fn(*mut Open) -> i32 = std::mem::transmute(open);
            let query: unsafe extern "system" fn(*mut Query) -> i32 = std::mem::transmute(query);
            let close: unsafe extern "system" fn(*const u32) -> i32 = std::mem::transmute(close);
            let mut adapter = Open { luid, handle: 0 };
            if open(&mut adapter) < 0 {
                return (None, None);
            }
            let ask = |kind: u32, data: *mut u32, words: u32| {
                let mut q = Query { handle: adapter.handle, kind, data: data.cast(), size: words * 4 };
                query(&mut q) >= 0
            };
            let mut bits = 0u32;
            let kind = ask(ADAPTER_TYPE, &mut bits, 1).then_some(bits);
            let mut address = [0u32; 3];
            let pci = ask(ADAPTER_ADDRESS, address.as_mut_ptr(), 3).then_some(address).filter(|a| a[0] != u32::MAX);
            close(&adapter.handle);
            (kind, pci)
        }
    }

    /// One adapter of DXGI's list, `preference` its place in the high-performance order.
    fn describe(adapter: &IDXGIAdapter1, desc: &DXGI_ADAPTER_DESC1, preference: usize) -> Adapter {
        let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        let (bits, pci) = kernel([desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart as u32]);
        // SAFETY: DXGI reports the driver package version for this interface.
        let driver = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok().map(|v| v as u64).filter(|&v| v != 0);
        Adapter {
            name: String::from_utf16_lossy(&desc.Description[..len]),
            vendor: desc.VendorId,
            memory_mib: Some(desc.DedicatedVideoMemory as u64 >> 20).filter(|&m| m > 0),
            driver,
            kind: classify(desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0, bits),
            pci,
            preference,
        }
    }

    /// DXGI's adapters in its order, with their descriptions; the software renderer left out.
    pub(crate) fn handles(factory: &IDXGIFactory6) -> Vec<(IDXGIAdapter1, Adapter)> {
        // SAFETY (all): the factory's own lists, ended by their error, and descriptions.
        let preferred: Vec<[u32; 2]> = (0..)
            .map_while(|n| unsafe { factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(n, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) }.ok())
            .filter_map(|a| unsafe { a.GetDesc1() }.ok())
            .map(|d| [d.AdapterLuid.LowPart, d.AdapterLuid.HighPart as u32])
            .collect();
        let mut found = Vec::new();
        for n in 0.. {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(n) }) else { break };
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let luid = [desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart as u32];
            let preference = preferred.iter().position(|&p| p == luid).unwrap_or(preferred.len());
            let about = describe(&adapter, &desc, preference);
            found.push((adapter, about));
        }
        found
    }

    /// The adapters, for the launcher. Empty when DXGI gives none.
    pub fn list() -> Vec<Adapter> {
        // SAFETY: a factory for enumeration only.
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory6>() }) else { return Vec::new() };
        handles(&factory).into_iter().map(|(_, a)| a).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: Kind = Kind::Virtual("test");
    const H: Kind = Kind::Hardware;
    const U: Kind = Kind::Unknown("test");

    fn pc(list: &[(&str, Kind, usize)]) -> Vec<Adapter> {
        list.iter()
            .map(|&(name, kind, preference)| {
                let vendor = if name.contains("NVIDIA") { NVIDIA } else { 0x8086 };
                Adapter { preference, ..Adapter::new(name, vendor, kind) }
            })
            .collect()
    }

    #[test]
    fn windows_driver_versions_become_nvidia_numbers() {
        let v = |a: u64, b: u64, c: u64, d: u64| (a << 48) | (b << 32) | (c << 16) | d;
        assert_eq!(nvidia_driver(v(32, 0, 16, 2147)), Some(62147));
        assert_eq!(nvidia_driver(v(32, 0, 15, 9186)), Some(59186));
        assert_eq!(nvidia_driver(v(31, 0, 15, 3623)), Some(53623));
        assert_eq!(nvidia_driver(0), None);
        for (n, inside) in [(61599, false), (61600, true), (62099, true), (62100, false)] {
            assert_eq!(NVIDIA_COMPILER_OOM.contains(&n), inside, "{n}");
        }
    }

    #[test]
    fn the_type_bits_say_what_an_adapter_is() {
        assert_eq!(classify(false, Some(0b11)), Kind::Hardware);
        assert!(matches!(classify(true, Some(0b11)), Kind::Virtual(_)));
        for bit in [2, 6, 7] {
            assert!(matches!(classify(false, Some(0b11 | 1 << bit)), Kind::Virtual(_)), "bit {bit}");
        }
        assert!(matches!(classify(false, None), Kind::Unknown(_)));
        assert_eq!(classify(false, None).suffix(), "");
    }

    #[test]
    fn same_names_are_numbered_with_the_hardware_one_plain() {
        let list = pc(&[("NVIDIA GeForce RTX 5070", V, 0), ("NVIDIA GeForce RTX 5070", H, 1), ("NVIDIA GeForce RTX 5070", V, 2)]);
        let keys = keys(&list);
        assert_eq!(keys, ["NVIDIA GeForce RTX 5070 [2]", "NVIDIA GeForce RTX 5070", "NVIDIA GeForce RTX 5070 [3]"]);
        // Each key picks its own entry; an old saved name means the hardware one.
        for (i, key) in keys.iter().enumerate() {
            assert_eq!(select(key, &list), Some(i), "{key}");
        }
        assert_eq!(select("5070", &list), Some(1));
        assert_eq!(select("nvidia", &list), Some(1));
        assert_eq!(select("NVIDIA GeForce RTX 5070 [9]", &list), Some(1), "a number that is gone");
        assert_eq!(select("#1", &list), Some(0));
        assert_eq!(automatic(&list), Some(1));
    }

    #[test]
    fn without_virtual_adapters_nothing_changes() {
        let list = pc(&[("Intel(R) UHD Graphics 770", H, 1), ("NVIDIA GeForce RTX 4070", H, 0)]);
        assert_eq!(automatic(&list), Some(1), "Windows' high-performance one");
        assert_eq!(select("", &list), None);
        assert_eq!(select("auto", &list), None);
        assert_eq!(select("intel", &list), Some(0));
        assert_eq!(select("4070", &list), Some(1));
        assert_eq!(select("radeon", &list), None);
        assert_eq!(select("#3", &list), None);
        // Windows not saying leaves its own order.
        let list = pc(&[("A", U, 0), ("B", H, 1)]);
        assert_eq!(automatic(&list), Some(0));
        // No adapter known to be hardware: as before, virtual or not.
        let list = pc(&[("A", V, 0), ("A", U, 1)]);
        assert_eq!((automatic(&list), select("a", &list)), (Some(0), Some(0)));
        assert_eq!(automatic(&[]), None);
    }

    /// Prints this PC's adapters: `cargo test -p larp-gpu this_pc_adapter_types -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "looks at this PC"]
    fn this_pc_adapter_types() {
        for a in list() {
            println!("{a:?} driver {:?}", a.driver.and_then(nvidia_driver));
        }
    }
}
