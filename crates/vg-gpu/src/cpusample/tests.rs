use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use super::modules::{Folders, Kind, Modules};
use super::symbols::{Symbols, tidy};
use super::tally::{NOWHERE, PLACES, Stack, Tally, ThreadLine, chain, place};
use super::unwind::{self, Place, RSP};
use super::*;

#[test]
fn the_switches_are_read() {
    let of = |set: &[(&str, &str)]| {
        asked(&|name| set.iter().find(|s| s.0 == name).map(|s| s.1.to_owned())).map(|a| (a.hz, a.every.as_secs()))
    };
    assert_eq!(of(&[]), None);
    assert_eq!(of(&[("VIGILANTE_CPU_SAMPLE", "0")]), None);
    assert_eq!(of(&[("VIGILANTE_CPU_SAMPLE", "x")]), None);
    assert_eq!(of(&[("VIGILANTE_CPU_SAMPLE", "1")]), Some((100.0, 10)));
    assert_eq!(of(&[("VIGILANTE_CPU_SAMPLE", "99999")]), Some((1000.0, 10)));
    assert_eq!(of(&[("VIGILANTE_CPU_SAMPLE", "250"), ("VIGILANTE_CPU_SAMPLE_EVERY", "30")]), Some((250.0, 30)));
}

fn synthetic_modules() -> Modules {
    Modules::of(&[
        (0x1000, 0x2000, "vigilante.exe", Kind::Ours),
        (0x7000_0000, 0x10000, "larp-image-00112233.dll", Kind::Title),
        (0x5000, 0x1000, "ntdll.dll", Kind::Named),
        (0x9000, 0x1000, "nvwgf2umx.dll", Kind::Plain),
    ])
}

fn namer(module: usize, rva: u32) -> Option<String> {
    match (module, rva) {
        (0, 0x10) => Some("host::submit".to_owned()),
        (0, 0x20) => Some("fence::wait".to_owned()),
        (2, 0x40) => Some("NtWaitForSingleObject".to_owned()),
        _ => None,
    }
}

fn stack(module: u16, rva: u32, caller: u32, title_rva: u32) -> Stack {
    Stack {
        module,
        rva,
        callers: [caller, 0, 0, 0],
        title: if title_rva == 0 { NOWHERE } else { 1 },
        title_rva,
        ..Stack::default()
    }
}

#[test]
fn a_place_is_named_with_who_asked() {
    let m = synthetic_modules();
    let of = |s: Stack, callers| chain(&m.all, &s, callers, &mut namer);
    assert_eq!(of(stack(0, 0x10, 0x20, 0x1234), 1), "host::submit");
    assert_eq!(of(stack(2, 0x40, 0x20, 0x1234), 3), "ntdll!NtWaitForSingleObject <- fence::wait <- title+0x1200");
    assert_eq!(of(stack(3, 0x80, 0, 0x1234), 1), "nvwgf2umx+0x80 <- title+0x1200");
    assert_eq!(of(stack(1, 0x4abc, 0, 0), 1), "title+0x4a00");
    assert_eq!(of(stack(0, 0x99, 0, 0), 1), "vigilante+0x99");
}

#[test]
fn the_report_splits_each_group_and_keeps_waits_apart() {
    let m = synthetic_modules();
    let line = |id, group: &str, ms, submitter| ThreadLine { id, group: group.to_owned(), ms, submitter };
    let mut t = Tally { seconds: 10.0, frames: 100, rounds: 1000, own_ms: 100.0, stopped_ms: 50.0, ..Tally::default() };
    t.threads = vec![line(1, "title threads", 3000.0, false), line(2, "submit thread (x)", 1.0, true)];
    // (Smaller than the submit thread, past the sixth place: it is not said.)
    for i in 0..6 {
        t.threads.push(line(10 + i, &format!("worker {i}"), 100.0, false));
    }
    t.running.insert((1, stack(1, 0x40, 0, 0)), 3);
    t.running.insert((1, stack(0, 0x10, 0, 0)), 1);
    t.running.insert((2, stack(3, 0x80, 0x10, 0)), 5);
    t.waiting.insert((1, stack(2, 0x40, 0x20, 0)), 4);
    let lines = t.lines(&m.all, &mut namer);
    assert_eq!(
        lines[..4],
        [
            "cpu sample: 10.0 s, 100 frames, 1000 looks; the sampler used 1.0% of a core and held threads 5.0 ms a second in all",
            "cpu sample [title threads]: 1 threads, 30.0 ms CPU a frame (30% of a core)",
            "cpu sample [title threads] running (4): vigilante.exe 25%, the title 75%; top: title+0x0 75%, host::submit 25%",
            "cpu sample [title threads] waiting (4): ntdll!NtWaitForSingleObject <- fence::wait 100%",
        ]
    );
    assert!(lines.iter().any(|l| l == "cpu sample [submit thread (x)] running (5): NVIDIA driver 100%; top: nvwgf2umx+0x80 <- host::submit 100%"), "{lines:#?}");
    assert!(!lines.iter().any(|l| l.contains("worker 5")), "{lines:#?}");
    assert_eq!(PLACES[place(Some(("D3D12Core.dll", Kind::Plain)))], "d3d12/dxgi");
    assert_eq!(PLACES[place(None)], "no module");
}

#[test]
fn symbols_are_tidied() {
    assert_eq!(tidy("vg_gpu::host::submitted::h0123456789abcdef"), "vg_gpu::host::submitted");
    assert_eq!(tidy("_ZN8larp_gpu4host9submitted17h0123456789abcdefE"), "vg_gpu::host::submitted");
    assert_eq!(tidy("alloc::vec::Vec<u8,alloc::alloc::Global>::push"), "alloc::vec::Vec::push");
    assert_eq!(tidy("NtWaitForSingleObject"), "NtWaitForSingleObject");
}

#[inline(never)]
fn a_function_to_name(x: u64) -> u64 {
    std::hint::black_box(x.wrapping_mul(0x1234_5677) ^ 0x55)
}

/// This build's own functions get their names from its `.pdb` (run in release too, where the
/// profile keeps line tables only), and Windows' exports theirs.
#[test]
fn functions_get_their_names() {
    std::hint::black_box(a_function_to_name(1));
    let modules = Modules::new();
    let mut symbols = Symbols::new();
    let own = modules.all.iter().find(|m| m.kind == Kind::Ours).unwrap();
    let rva = (a_function_to_name as *const () as u64 - own.base) as u32;
    let name = symbols.name(own, rva).expect("a name from the .pdb");
    println!("own: {name}");
    assert!(name.contains("a_function_to_name"), "{name}");
    assert_eq!(symbols.check(&modules), "yes");
}

/// Names in a built executable beside its `.pdb` (`VIGILANTE_TEST_SYMBOL_EXE=<path>`): most of the
/// functions its `.pdata` lists get one.
#[test]
#[ignore = "needs a built executable: VIGILANTE_TEST_SYMBOL_EXE"]
fn a_built_executable_has_names() {
    let path = std::env::var("VIGILANTE_TEST_SYMBOL_EXE").expect("VIGILANTE_TEST_SYMBOL_EXE");
    let data = std::fs::read(&path).unwrap();
    let long = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    let short = |at: usize| u16::from_le_bytes(data[at..at + 2].try_into().unwrap()) as usize;
    let nt = long(0x3c);
    let (sections, optional) = (short(nt + 6), short(nt + 20));
    let (pdata, bytes, size) = (long(nt + 24 + 112 + 3 * 8), long(nt + 24 + 116 + 3 * 8), long(nt + 24 + 56));
    let offset = (0..sections)
        .map(|i| nt + 24 + optional + i * 40)
        .find(|s| (long(s + 12)..long(s + 12) + long(s + 8)).contains(&pdata))
        .map(|s| pdata - long(s + 12) + long(s + 20))
        .unwrap();
    let mut symbols = Symbols::new();
    let (mut asked, mut named, mut ours) = (0, 0, Vec::new());
    for i in (0..bytes / 12).step_by(97) {
        let rva = long(offset + i * 12) as u32;
        asked += 1;
        if let Some(name) = symbols.at(&path, 0x2_0000_0000, size as u32, rva, false) {
            named += 1;
            if name.contains("vg_gpu::") && ours.len() < 5 {
                ours.push(name);
            }
        }
    }
    println!("{named} of {asked} named; e.g. {ours:#?}");
    assert!(named * 100 >= asked * 90, "{named} of {asked}");
    assert!(!ours.is_empty());
}

#[test]
fn an_address_is_in_one_module_or_none() {
    let m = Modules::of(&[
        (0x5000, 0x1000, "ntdll.dll", Kind::Named),
        (0x1000, 0x2000, "larp.exe", Kind::Ours),
        (0x3000, 0x800, "larp-image-1.dll", Kind::Title),
    ]);
    let name = |a| m.find(a).map(|i| m.all[i].name.as_str());
    assert_eq!(name(0xfff), None);
    assert_eq!(name(0x1000), Some("larp.exe"));
    assert_eq!(name(0x2fff), Some("larp.exe"));
    assert_eq!(name(0x3000), Some("larp-image-1.dll"));
    assert_eq!(name(0x3800), None);
    assert_eq!(name(0x5fff), Some("ntdll.dll"));
    assert_eq!(name(0x6000), None);
    assert_eq!(name(u64::MAX), None);
}

#[test]
fn what_is_looked_into_goes_by_folder() {
    let f = Folders::new(Some(r"c:\cache\images"), &[r"c:\windows", r"c:\larp"]);
    assert_eq!(f.kind(r"C:\larp\larp.exe", true), Kind::Ours);
    assert_eq!(
        f.kind(r"C:\cache\images\larp-image-0011.dll", false),
        Kind::Title
    );
    assert_eq!(
        f.kind(r"C:\Cache\Images\middleware.dll", false),
        Kind::Title
    );
    assert_eq!(f.kind(r"D:\larp-image-0011.dll", false), Kind::Title);
    assert_eq!(f.kind(r"C:\Windows\System32\ntdll.dll", false), Kind::Named);
    assert_eq!(
        f.kind(r"C:\Windows\System32\DriverStore\nv\nvwgf2umx.dll", false),
        Kind::Plain
    );
    assert_eq!(f.kind(r"C:\larp\other.dll", false), Kind::Plain);
    // Not a folder that only begins like one of them; and the title's own folder.
    assert_eq!(f.kind(r"C:\windowsapps\x.dll", false), Kind::Closed);
    assert_eq!(f.kind(r"E:\some\where\x.dll", false), Kind::Closed);
}

#[test]
fn threads_are_grouped_by_name_or_where_they_began() {
    let m = Modules::of(&[
        (0x1000, 0x2000, "larp.exe", Kind::Ours),
        (0x7000_0000, 0x1000, "larp-image-1.dll", Kind::Title),
        (0x5000, 0x1000, "ntdll.dll", Kind::Named),
    ]);
    let at = |i: usize, address: u64| Some((&m.all[i], address));
    assert_eq!(group("larp-pipelines-12", None), "larp-pipelines-*");
    assert_eq!(group("dstorage 3", None), "dstorage *");
    assert_eq!(group("larp-window", at(0, 0x1100)), "larp-window");
    assert_eq!(group("title-main", at(0, 0x1100)), "title-main");
    assert_eq!(
        group("", at(1, 0x7000_0123)),
        "title threads begun at +0x123"
    );
    assert_eq!(group("", at(0, 0x1100)), "unnamed of ours");
    assert_eq!(group("", at(2, 0x5100)), "unnamed, begun in ntdll.dll");
    assert_eq!(group("", None), "unnamed");
}

#[test]
fn unwind_information_is_read_and_followed() {
    // push rbx; push rdi; sub rsp, 0x28: last step first.
    let image: Vec<u8> = vec![1, 6, 3, 0, 6, 0x42, 2, 0x70, 1, 0x30, 0, 0];
    let read = |rva: u32, b: &mut [u8]| {
        image
            .get(rva as usize..rva as usize + b.len())
            .map(|f| b.copy_from_slice(f))
            .is_some()
    };
    let u = unwind::parse(&read, 0).unwrap();
    assert_eq!(unwind::parse(&read, 11), None);
    let stack = |a: u64| (0x100..0x200).contains(&a).then_some(a);
    let mut regs = [0; 16];
    regs[RSP] = 0x100;
    let begin = Place { rip: 1, regs };
    // In the body: past 0x28 bytes, rdi, rbx and the return address.
    let mut p = begin;
    assert!(unwind::step(&mut p, Some(&u), 50, &stack));
    assert_eq!(
        (p.rip, p.regs[7], p.regs[3], p.regs[RSP]),
        (0x138, 0x128, 0x130, 0x140)
    );
    // After the first push alone.
    let mut p = begin;
    assert!(unwind::step(&mut p, Some(&u), 1, &stack));
    assert_eq!(
        (p.rip, p.regs[7], p.regs[3], p.regs[RSP]),
        (0x108, 0, 0x100, 0x110)
    );
    // A function without any: the return address is on top.
    let mut p = begin;
    assert!(unwind::step(&mut p, None, 0, &stack));
    assert_eq!((p.rip, p.regs[RSP]), (0x100, 0x108));
    // Beyond the copy it ends.
    let mut p = begin;
    p.regs[RSP] = 0x1f8;
    assert!(!unwind::step(&mut p, Some(&u), 50, &stack));
    // The same function's end: add rsp, 0x28; pop rdi; pop rbx; ret, and from its middle.
    let code = [0x48, 0x83, 0xc4, 0x28, 0x5f, 0x5b, 0xc3, 0xcc];
    let mut p = begin;
    assert!(unwind::epilogue(&mut p, &code, &stack, &|_| false));
    assert_eq!((p.rip, p.regs[RSP]), (0x138, 0x140));
    let mut p = begin;
    assert!(unwind::epilogue(&mut p, &code[5..], &stack, &|_| false));
    assert_eq!((p.rip, p.regs[3], p.regs[RSP]), (0x108, 0x100, 0x110));
    // Not an epilogue: untouched.
    let mut p = begin;
    assert!(!unwind::epilogue(
        &mut p,
        &[0x48, 0x89, 0x5c, 0x24, 8],
        &stack,
        &|_| true
    ));
    assert_eq!(p, begin);
}

/// The walk here against Windows' own (`RtlVirtualUnwind`), frame by frame, from inside a callback
/// of Windows (kernel32, which lists locales), so system libraries' tables are walked too.
#[test]
fn the_walk_agrees_with_windows() {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        RtlCaptureContext, RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER,
    };
    #[inline(never)]
    fn check() -> usize {
        let mut modules = Modules::new();
        let mut shot = Shot::new();
        let mut theirs = Shot::new();
        // SAFETY: an aligned context.
        unsafe { RtlCaptureContext(&mut theirs.context.0) };
        let rsp = theirs.context.0.Rsp;
        shot.context.0 = theirs.context.0;
        let mut block = 0u64;
        // SAFETY: the thread's block's own first words: its stack's top is the second.
        unsafe { std::arch::asm!("mov {}, gs:[8]", out(reg) block) };
        let bytes = ((block - rsp) as usize).min(COPIED) & !7;
        shot.copied = peek(rsp, shot.stack.as_mut_ptr().cast(), bytes);
        assert_eq!(shot.copied, bytes);
        let mut ours = shot.place();
        let word = |a: u64| shot.word(a);
        let mut frames = 0;
        loop {
            let c = &mut theirs.context.0;
            let mut base = 0;
            // SAFETY: a walk up this thread's own stack.
            let entry = unsafe { RtlLookupFunctionEntry(c.Rip, &mut base, std::ptr::null_mut()) };
            let module = modules.find(ours.rip).expect("a module");
            let m = &mut modules.all[module];
            let rva = (ours.rip - m.base) as u32;
            match m.function(rva) {
                None => {
                    assert!(entry.is_null(), "frame {frames} {}+{rva:#x}", m.name);
                    return frames;
                }
                Some(f) => {
                    let u = m.unwind(f[2]).expect("its unwind information");
                    if !unwind::step(&mut ours, Some(&u), rva - f[0], &word) || ours.rip == 0 {
                        return frames;
                    }
                }
            }
            let (mut data, mut frame) = (std::ptr::null_mut(), 0);
            // SAFETY: as above, with the entry just found.
            unsafe {
                RtlVirtualUnwind(
                    UNW_FLAG_NHANDLER,
                    base,
                    c.Rip,
                    entry,
                    c,
                    &mut data,
                    &mut frame,
                    std::ptr::null_mut(),
                )
            };
            assert_eq!(
                (ours.rip, ours.regs[RSP]),
                (c.Rip, c.Rsp),
                "frame {frames}, {}+{rva:#x}",
                m.name
            );
            assert_eq!(
                (ours.regs[3], ours.regs[5], ours.regs[6], ours.regs[7]),
                (c.Rbx, c.Rbp, c.Rsi, c.Rdi)
            );
            assert_eq!(ours.regs[12..], [c.R12, c.R13, c.R14, c.R15]);
            frames += 1;
        }
    }
    unsafe extern "system" {
        // (It calls back for each locale.)
        fn EnumSystemLocalesEx(
            f: unsafe extern "system" fn(*const u16, u32, isize) -> i32,
            flags: u32,
            with: isize,
            reserved: isize,
        ) -> i32;
    }
    unsafe extern "system" fn back(_: *const u16, _: u32, with: isize) -> i32 {
        // SAFETY: the counter below.
        unsafe { *(with as *mut usize) = check() };
        0
    }
    let direct = check();
    let mut inside = 0usize;
    // SAFETY: a callback of the kind asked for, which ends the enumeration at once.
    unsafe { EnumSystemLocalesEx(back, 0, (&raw mut inside) as isize, 0) };
    assert!(direct >= 5, "{direct}");
    assert!(inside > direct, "{inside} {direct}");
}

#[inline(never)]
fn busy_in_larp(stop: &AtomicBool, count: &AtomicU64) {
    let mut x = 1u64;
    while !stop.load(Ordering::Relaxed) {
        for _ in 0..1000 {
            x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
        }
        count.fetch_add(x | 1, Ordering::Relaxed);
    }
}

/// Works for a few milliseconds, then sleeps: busy enough for its waits to be looked at.
#[inline(never)]
fn works_then_sleeps(stop: &AtomicBool, count: &AtomicU64) {
    while !stop.load(Ordering::Relaxed) {
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_millis(4) {
            count.fetch_add(1, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(6));
    }
}

/// A busy thread is found with its function, a sleeping one's waits with who asked, apart from the
/// work, while other threads allocate, load libraries and begin and end threads all the time (each
/// of them stopped again and again holding those locks). A deadlock would hang the test.
#[test]
fn busy_and_waiting_threads_are_found_while_others_allocate() {
    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicU64::new(0));
    let start = |name: &str, f: Box<dyn FnOnce(&AtomicBool, &AtomicU64) + Send>| {
        let (stop, count) = (stop.clone(), count.clone());
        std::thread::Builder::new().name(name.into()).spawn(move || f(&stop, &count)).unwrap()
    };
    let mut threads = vec![
        start("larp-busy-0", Box::new(busy_in_larp)),
        start("larp-naps", Box::new(works_then_sleeps)),
        start(
            "larp-loads",
            Box::new(|stop, _| {
                use windows_sys::Win32::Foundation::FreeLibrary;
                use windows_sys::Win32::System::LibraryLoader::LoadLibraryA;
                while !stop.load(Ordering::Relaxed) {
                    // SAFETY: a small library of Windows', loaded and let go.
                    unsafe { FreeLibrary(LoadLibraryA(c"version.dll".as_ptr().cast())) };
                    std::thread::spawn(|| drop(vec![1u8; 100_000])).join().unwrap();
                }
            }),
        ),
    ];
    for i in 0..4 {
        threads.push(start(
            &format!("allocates-{i}"),
            Box::new(|stop, _| {
                let mut kept = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    for n in 1..200usize {
                        kept.push(vec![n as u8; n * 97]);
                    }
                    kept.clear();
                }
            }),
        ));
    }
    std::thread::sleep(Duration::from_millis(50));
    let (tally, modules) = std::thread::spawn(|| {
        let mut sampler = Sampler::new(200.0, 0);
        sampler.run_for(Duration::from_secs(4));
        (sampler.window(40), sampler.modules)
    })
    .join()
    .unwrap();
    stop.store(true, Ordering::Relaxed);
    threads.into_iter().for_each(|t| t.join().unwrap());

    let mut symbols = Symbols::new();
    let lines = tally.lines(&modules.all, &mut |m, rva| symbols.name(modules.all.get(m)?, rva));
    for l in &lines {
        println!("{l}");
    }
    let of = |what: &str| lines.iter().find(|l| l.starts_with(what)).cloned().unwrap_or_default();
    let busy = of("cpu sample [larp-busy-*] running");
    assert!(busy.contains("busy_in_larp") || busy.contains("black_box"), "{busy}");
    assert!(busy.contains("vigilante.exe"), "{busy}");
    let naps = of("cpu sample [larp-naps] waiting");
    assert!(naps.contains("ntdll!") && naps.contains("works_then_sleeps"), "{naps}");
}
