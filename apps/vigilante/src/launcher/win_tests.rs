//! The window without showing it: pages painted into a bitmap at the scales
//! the launcher takes, and the scrollbar's mouse and keyboard messages sent
//! to hidden windows. Nothing here reads the driver or elevates.

use super::*;

const SCALES: [f32; 6] = [0.7, 1.0, 1.25, 1.5, 1.75, 2.0];

/// An RTX 4070 on driver 32.0.16.`build` (2147 is 621.47).
fn nvidia(build: u64) -> vg_gpu::adapters::Adapter {
    use vg_gpu::adapters::{Adapter, Kind, NVIDIA};
    Adapter { memory_mib: Some(12010), driver: Some((32u64 << 48) | (16 << 16) | build), ..Adapter::new("NVIDIA GeForce RTX 4070", NVIDIA, Kind::Hardware) }
}

fn test_ui(scale: f32) -> Ui {
    let dir = std::env::temp_dir().join(format!("vig-window-test-{}", std::process::id()));
    let mut ui = startup::blank_ui(scale, startup::fonts_at(scale), null_mut(), ProfileStore::new(dir), layout::groups());
    ui.gpu = "NVIDIA GeForce RTX 4070".to_owned();
    ui.gpus = vec![ui.gpu.clone()];
    ui.adapters = vec![nvidia(2147)];
    ui.cache = "Warm \u{b7} 120 files, 1.2 GB".to_owned();
    ui.heap = Heap::Set(2048);
    ui
}

fn fill_log(ui: &mut Ui, lines: usize) {
    ui.show_log = true;
    ui.log_head = "GAME RUNNING".to_owned();
    ui.log.push((1..=lines).map(|n| format!("2026-12-08T10:00:00Z  INFO VIgilante: line number {n} of the test log")));
}

/// Paints the window; with `VIGILANTE_TEST_SHOTS` set, also writes it there as `name`.bmp.
fn shoot(ui: &mut Ui, name: &str) -> (i32, Vec<u32>) {
    let (w, h) = ((W as f32 * ui.scale).round() as i32, (H as f32 * ui.scale).round() as i32);
    // SAFETY: GDI objects made, used and freed here.
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
        let bi = BITMAPINFO { bmiHeader: header, bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }] };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bmp.is_null() && !bits.is_null());
        let old = SelectObject(dc, bmp);
        paint(ui, dc);
        GdiFlush();
        let rows = std::slice::from_raw_parts(bits.cast::<u32>(), (w * h) as usize);
        let picture: Vec<u32> = rows.chunks(w as usize).rev().flatten().copied().collect();
        if let Some(out) = std::env::var_os("VIGILANTE_TEST_SHOTS") {
            let size = (w * h * 4) as usize;
            let mut file = Vec::with_capacity(54 + size);
            file.extend_from_slice(b"BM");
            file.extend_from_slice(&((54 + size) as u32).to_le_bytes());
            file.extend_from_slice(&[0; 4]);
            file.extend_from_slice(&54u32.to_le_bytes());
            file.extend_from_slice(std::slice::from_raw_parts((&raw const header).cast::<u8>(), 40));
            file.extend_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), size));
            std::fs::write(std::path::Path::new(&out).join(format!("{name}.bmp")), file).unwrap();
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        (w, picture)
    }
}

fn rect_for(ui: &Ui, a: Action) -> Option<RECT> {
    ui.hits.iter().find(|h| h.1 == a).map(|h| h.0)
}

fn overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[test]
fn the_play_page_fits_at_every_scale() {
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        for warn in [false, true] {
            let mut ui = test_ui(scale);
            if warn {
                ui.heap = Heap::Default;
            }
            fill_log(&mut ui, 400);
            shoot(&mut ui, &format!("play-log-{pct}{}", if warn { "-warn" } else { "" }));
            let track = ui.bar.unwrap().track;
            // The log reaches to within a line, a margin and the filter chips of the cells below it, and never into them.
            let cells = rect_for(&ui, Action::ProfileCell).unwrap().top;
            assert!(track.bottom < cells, "{scale} {warn}");
            let gap = (cells - track.bottom) as f32 / scale;
            assert!(gap <= 12.0 + 12.0 + 18.0 + 30.0, "{scale} {warn}: {gap} units of empty space under the log");
            assert!(ui.log.rows() >= 18, "{scale} {warn}: {} rows", ui.log.rows());
            assert!(rect_for(&ui, Action::ScrollBar).is_some());
            assert_eq!(rect_for(&ui, Action::HeapFix).is_some(), warn);
            if let Some(fix) = rect_for(&ui, Action::HeapFix) {
                assert!(!overlap(fix, rect_for(&ui, Action::LogHide).unwrap()));
                assert!(fix.bottom < track.top);
            }
        }
        // Scrolled up, and without the log (the banner and the warning).
        let mut ui = test_ui(scale);
        ui.heap = Heap::Default;
        fill_log(&mut ui, 400);
        shoot(&mut ui, "unused");
        ui.log.scroll_by(-150);
        shoot(&mut ui, &format!("play-log-{pct}-scrolled"));
        assert!(rect_for(&ui, Action::LogEnd).is_some());
        ui.show_log = false;
        wheap::apply(&mut ui, Heap::Default, Some((2048, super::heap::Outcome::Declined)));
        shoot(&mut ui, &format!("play-banner-{pct}-declined"));
        assert!(rect_for(&ui, Action::HeapFix).is_some() && rect_for(&ui, Action::LogShow).is_some());
        wheap::apply(&mut ui, Heap::Set(2048), Some((2048, super::heap::Outcome::Ended(0))));
        shoot(&mut ui, &format!("play-banner-{pct}-done"));
        assert!(rect_for(&ui, Action::HeapFix).is_none());
    }
}

#[test]
fn no_warning_for_another_make_or_an_unread_heap() {
    for (heap, pick) in [(Heap::NotNvidia, ""), (Heap::Unreadable, ""), (Heap::Unknown, ""), (Heap::Set(1024), ""), (Heap::Default, "AMD Radeon RX 7800 XT")] {
        let mut ui = test_ui(1.0);
        ui.heap = heap;
        if !pick.is_empty() {
            ui.adapters.push(vg_gpu::adapters::Adapter::new(pick, 0x1002, vg_gpu::adapters::Kind::Hardware));
            ui.gpu_pick = pick.to_owned();
        }
        shoot(&mut ui, "unused");
        assert!(rect_for(&ui, Action::HeapFix).is_none(), "{heap:?} {pick}");
    }
}

/// The three runtime files, all of one version, in System32.
fn runtime(version: [u16; 4]) -> Vec<super::super::vcredist::Found> {
    use super::super::vcredist::{FILES, Found};
    FILES.iter().map(|&name| Found { name, system: Some(Some(version)), beside: None }).collect()
}

#[test]
fn the_runtime_warning_stacks_over_the_heap_one() {
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        let mut ui = test_ui(scale);
        ui.runtime = runtime([14, 44, 35211, 0]);
        shoot(&mut ui, "unused");
        assert!(rect_for(&ui, Action::RuntimeFix).is_none(), "{scale}: a new runtime");
        ui.runtime = runtime([14, 29, 30133, 0]);
        fill_log(&mut ui, 400);
        shoot(&mut ui, &format!("play-runtime-{pct}"));
        let fix = rect_for(&ui, Action::RuntimeFix).unwrap();
        assert!(fix.bottom < ui.bar.unwrap().track.top);
        // Both warnings: neither button on the other, the log still usable above the cells.
        ui.heap = Heap::Default;
        shoot(&mut ui, &format!("play-runtime-{pct}-both"));
        let (fix, heap) = (rect_for(&ui, Action::RuntimeFix).unwrap(), rect_for(&ui, Action::HeapFix).unwrap());
        assert!(fix.bottom < heap.top && !overlap(heap, rect_for(&ui, Action::LogHide).unwrap()));
        let track = ui.bar.unwrap().track;
        assert!(heap.bottom < track.top && track.bottom < rect_for(&ui, Action::ProfileCell).unwrap().top);
        assert!(ui.log.rows() >= 14, "{scale}: {} rows", ui.log.rows());
        // The banner, a copy beside the program (no install to offer) and a refused prompt.
        ui.show_log = false;
        ui.runtime_note = Some("Windows' admin question was answered No. Nothing was changed.".to_owned());
        shoot(&mut ui, &format!("play-runtime-{pct}-declined"));
        assert!(rect_for(&ui, Action::RuntimeFix).is_some() && rect_for(&ui, Action::ProfileChip).is_some());
        ui.runtime_note = None;
        ui.runtime = runtime([14, 44, 35211, 0]);
        ui.runtime[0].beside = Some(Some([14, 29, 30133, 0]));
        shoot(&mut ui, &format!("play-runtime-{pct}-beside"));
        assert!(rect_for(&ui, Action::RuntimeFix).is_none());
    }
}

#[test]
fn three_warnings_fit_the_play_page() {
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        let mut ui = test_ui(scale);
        shoot(&mut ui, "unused");
        assert!(rect_for(&ui, Action::DriverPage).is_none(), "{scale}: 621.47 is not warned about");
        ui.adapters = vec![nvidia(1692)];
        ui.runtime = runtime([14, 29, 30133, 0]);
        ui.heap = Heap::Default;
        fill_log(&mut ui, 400);
        shoot(&mut ui, &format!("play-three-{pct}"));
        let [a, b, c] = [Action::RuntimeFix, Action::DriverPage, Action::HeapFix].map(|a| rect_for(&ui, a).unwrap());
        assert!(a.bottom < b.top && b.bottom < c.top, "{scale}");
        let track = ui.bar.unwrap().track;
        assert!(c.bottom < track.top && track.bottom < rect_for(&ui, Action::ProfileCell).unwrap().top);
        assert!(!overlap(c, rect_for(&ui, Action::LogHide).unwrap()));
        assert!(ui.log.rows() >= 9, "{scale}: {} rows", ui.log.rows());
        // With the banner: its profile chip and "Show log" stay apart and on it.
        ui.show_log = false;
        shoot(&mut ui, &format!("play-three-{pct}-banner"));
        let (chip, show) = (rect_for(&ui, Action::ProfileChip).unwrap(), rect_for(&ui, Action::LogShow).unwrap());
        assert!(show.top > c.bottom && chip.top > show.bottom && chip.bottom < rect_for(&ui, Action::ProfileCell).unwrap().top, "{scale}");
        // A card of another make: neither the driver's nor the heap's.
        ui.adapters[0].vendor = 0x1002;
        shoot(&mut ui, "unused");
        assert!(rect_for(&ui, Action::DriverPage).is_none() && rect_for(&ui, Action::HeapFix).is_none());
    }
}

#[test]
fn a_virtual_adapter_is_marked_and_not_the_default() {
    use vg_gpu::adapters::Kind;
    let mut ui = test_ui(1.0);
    let virtual_one = vg_gpu::adapters::Adapter { kind: Kind::Virtual("test"), ..nvidia(1692) };
    ui.adapters = vec![virtual_one, vg_gpu::adapters::Adapter { preference: 1, ..nvidia(2147) }];
    ui.gpus = vg_gpu::adapters::keys(&ui.adapters);
    assert_eq!([ui.label(0), ui.label(1)], ["NVIDIA GeForce RTX 4070 [2] (virtual)", "NVIDIA GeForce RTX 4070 (hardware)"]);
    // Automatic is the hardware one, and the warnings are about it.
    shoot(&mut ui, "play-virtual");
    assert!(rect_for(&ui, Action::DriverPage).is_none());
    ui.gpu_pick = ui.gpus[0].clone();
    shoot(&mut ui, "play-virtual-picked");
    assert!(rect_for(&ui, Action::DriverPage).is_some(), "the chosen one's driver");
}

/// Reads this PC's own files; changes nothing.
#[test]
fn file_versions_are_read() {
    let found = wruntime::read_now();
    assert_eq!(found.len(), 3);
    let v = wruntime::file_version(std::path::Path::new("C:\\Windows\\System32\\kernel32.dll")).unwrap();
    assert!(v[0] >= 6, "{v:?}");
    // The runtime of the PC that builds this is there, and is a 14.
    assert!(found[0].system.flatten().is_some_and(|v| v[0] == 14), "{found:?}");
    assert_eq!(wruntime::file_version(std::path::Path::new("C:\\no-such-file.dll")), None);
    println!("{found:#?}");
}

pub(super) fn point(x: i32, y: i32) -> LPARAM {
    ((y as u32) << 16 | (x as u32 & 0xFFFF)) as LPARAM
}

type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// A window that is never shown, with the procedure under test. Its class stays
/// registered until the test process ends.
fn hidden_window(class: &str, proc: Proc) -> HWND {
    // SAFETY: strings and the class struct live through their calls.
    unsafe {
        let inst = GetModuleHandleW(null());
        let name = wide(class);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = inst;
        wc.lpszClassName = name.as_ptr();
        assert!(RegisterClassExW(&wc) != 0);
        let hwnd = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, W, H, null_mut(), null_mut(), inst, null());
        assert!(!hwnd.is_null());
        hwnd
    }
}

/// A test window's state with a profile to list variables for.
fn list_ui(scale: f32, page: Page) -> Ui {
    let mut ui = test_ui(scale);
    ui.page = page;
    ui.profiles = vec![Stored { path: std::env::temp_dir().join("vig-scroll-test.ini"), profile: Profile::default(), base: None }];
    ui.sel = Some(0);
    ui
}

#[test]
fn the_lists_have_the_logs_scrollbar_at_every_scale() {
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        for (page, name) in [(Page::Advanced, "advanced"), (Page::Settings, "settings")] {
            let mut ui = list_ui(scale, page);
            // The longest group of SETTINGS, so that it has something to scroll.
            ui.group = (0..ui.groups.len()).max_by_key(|&g| ui.groups[g].items.len()).unwrap();
            shoot(&mut ui, &format!("{name}-{pct}"));
            let bar = ui.bar.unwrap();
            assert!(bar.view.max() > 0, "{name}: nothing to scroll");
            assert_eq!(((bar.track.right - bar.track.left) as f32 / scale).round() as i32, wscroll::WIDTH);
            // Nothing else takes the mouse where the bar is.
            for (r, a) in &ui.hits {
                assert!(*a == Action::ScrollBar || !overlap(*r, bar.track), "{name} {scale}: a hit under the scrollbar");
            }
        }
    }
}

#[test]
fn the_wheel_the_scrollbar_and_the_keys_move_the_variables() {
    // SAFETY: a window of this thread, never shown, destroyed at the end.
    unsafe {
        let hwnd = hidden_window("VigilanteListTest", main_proc);
        let mut ui = list_ui(1.0, Page::Advanced);
        shoot(&mut ui, "unused");
        UI.with(|u| *u.borrow_mut() = Some(ui));
        let at = || with_ui(|ui| ui.escroll).unwrap();
        let repaint = || with_ui(|ui| shoot(ui, "unused")).unwrap();
        let bar = with_ui(|ui| ui.bar.unwrap()).unwrap();
        let (max, track) = (bar.view.max() as i32, bar.track);
        let page = (bar.view.shown - bar.view.line) as i32;
        let key = |k: u16| {
            SendMessageW(hwnd, WM_KEYDOWN, usize::from(k), 0);
            repaint();
        };

        SendMessageW(hwnd, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0);
        assert_eq!(at(), 60);
        SendMessageW(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
        assert_eq!(at(), 0);
        key(VK_DOWN);
        assert_eq!(at(), 60);
        key(VK_UP);
        assert_eq!(at(), 0);
        key(VK_NEXT);
        assert_eq!(at(), page);
        key(VK_PRIOR);
        assert_eq!(at(), 0);
        key(VK_END);
        assert_eq!(at(), max);
        key(VK_HOME);
        assert_eq!(at(), 0);

        // Drag the thumb to the bottom and let go.
        let x = (track.left + track.right) / 2;
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.top + 2));
        assert!(with_ui(|ui| ui.bar_grab.is_some()).unwrap());
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, point(x - 300, track.bottom + 80));
        assert_eq!(at(), max);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, track.bottom));
        assert!(with_ui(|ui| ui.bar_grab.is_none()).unwrap());
        SendMessageW(hwnd, WM_MOUSEMOVE, 0, point(x, track.top));
        assert_eq!(at(), max, "no drag without the button");

        // A press on the track above the thumb goes up a page.
        repaint();
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.top + 2));
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, track.top + 2));
        assert_eq!(at(), max - page);

        // While the search box is typed in, Home and End are its own; the pages still turn.
        repaint();
        with_ui(|ui| ui.efocus = true);
        let before = at();
        key(VK_HOME);
        key(VK_END);
        assert_eq!(at(), before);
        key(VK_PRIOR);
        assert_eq!(at(), before - page);
        assert!(with_ui(|ui| ui.efocus && ui.search.field.is_empty()).unwrap());

        // A search that leaves nothing to scroll has no bar, and the keys do nothing.
        with_ui(|ui| {
            ui.search.field.set("no such variable at all");
            ui.efocus = false;
        });
        repaint();
        assert!(with_ui(|ui| rect_for(ui, Action::ScrollBar).is_none()).unwrap());
        key(VK_END);
        assert_eq!(at(), 0);

        // SETTINGS takes the same keys, per group.
        with_ui(|ui| {
            ui.page = Page::Settings;
            ui.group = (0..ui.groups.len()).max_by_key(|&g| ui.groups[g].items.len()).unwrap();
        });
        repaint();
        let (group, max) = with_ui(|ui| (ui.group, ui.bar.unwrap().view.max() as i32)).unwrap();
        key(VK_END);
        assert_eq!(with_ui(|ui| ui.scroll[group]).unwrap(), max);
        key(VK_HOME);
        assert_eq!(with_ui(|ui| ui.scroll[group]).unwrap(), 0);

        UI.with(|u| *u.borrow_mut() = None);
        DestroyWindow(hwnd);
    }
}

#[test]
fn the_wheel_the_scrollbar_and_the_keys_move_the_log() {
    // SAFETY: a window of this thread, never shown, destroyed at the end.
    unsafe {
        let hwnd = hidden_window("VigilanteLogTest", main_proc);

        let mut ui = test_ui(1.0);
        fill_log(&mut ui, 400);
        shoot(&mut ui, "unused");
        UI.with(|u| *u.borrow_mut() = Some(ui));
        let state = || with_ui(|ui| (ui.log.first(), ui.log.following())).unwrap();
        let repaint = || with_ui(|ui| shoot(ui, "unused")).unwrap();
        let rows = with_ui(|ui| ui.log.rows()).unwrap();
        let end = 400 - rows;
        assert_eq!(state(), (end, true));
        let key = |k: u16| {
            SendMessageW(hwnd, WM_KEYDOWN, usize::from(k), 0);
        };

        SendMessageW(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
        assert_eq!(state(), (end - 3, false));
        SendMessageW(hwnd, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0);
        assert_eq!(state(), (end, true));
        key(VK_UP);
        assert_eq!(state(), (end - 1, false));
        key(VK_DOWN);
        assert_eq!(state(), (end, true));
        key(VK_PRIOR);
        assert_eq!(state(), (end - (rows - 1), false));
        key(VK_NEXT);
        assert_eq!(state(), (end, true));
        key(VK_HOME);
        assert_eq!(state(), (0, false));
        key(VK_END);
        assert_eq!(state(), (end, true));

        // Drag the thumb from the bottom to the top and let go.
        repaint();
        let track = with_ui(|ui| ui.bar.unwrap().track).unwrap();
        let x = (track.left + track.right) / 2;
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.bottom - 2));
        assert!(with_ui(|ui| ui.bar_grab.is_some()).unwrap());
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, point(x - 200, track.top - 50));
        assert_eq!(state(), (0, false));
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, track.top));
        assert!(with_ui(|ui| ui.bar_grab.is_none()).unwrap());
        SendMessageW(hwnd, WM_MOUSEMOVE, 0, point(x, track.bottom));
        assert_eq!(state(), (0, false), "no drag without the button");

        // A press under the thumb goes down a page; "Newest" returns to the end.
        repaint();
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.bottom - 2));
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, track.bottom - 2));
        assert_eq!(state(), (rows - 1, false));
        repaint();
        let newest = with_ui(|ui| rect_for(ui, Action::LogEnd)).unwrap().unwrap();
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(newest.left + 5, newest.top + 5));
        assert_eq!(state(), (end, true));

        // The keys and the wheel leave a hidden log alone.
        with_ui(|ui| ui.show_log = false);
        key(VK_HOME);
        SendMessageW(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
        assert_eq!(state(), (end, true));

        UI.with(|u| *u.borrow_mut() = None);
        DestroyWindow(hwnd);
    }
}

#[test]
fn the_search_box_behaves_like_an_input() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_CONTROL, VK_DELETE, VK_LEFT, VK_SHIFT};
    // SAFETY: a window of this thread, never shown, destroyed at the end; the key state set is this thread's.
    unsafe {
        let hwnd = hidden_window("VigilanteSearchTest", main_proc);
        let mut ui = list_ui(1.0, Page::Advanced);
        shoot(&mut ui, "unused");
        UI.with(|u| *u.borrow_mut() = Some(ui));
        let repaint = || with_ui(|ui| shoot(ui, "unused")).unwrap();
        let state = || with_ui(|ui| (ui.search.field.text().to_owned(), ui.search.field.selected().to_owned(), ui.search.field.caret())).unwrap();
        let is = |text: &str, sel: &str, caret: usize| assert_eq!(state(), (text.to_owned(), sel.to_owned(), caret));
        let area = with_ui(|ui| rect_for(ui, Action::EnvFilter)).unwrap().unwrap();
        let (left, y) = (area.left + 14, (area.top + area.bottom) / 2);
        let down = |x: i32| {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, y));
            repaint();
        };
        let up = |x: i32| {
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, y));
        };
        let typed = |s: &str| {
            for c in s.chars() {
                SendMessageW(hwnd, WM_CHAR, c as usize, 0);
            }
            repaint();
        };
        let key = |k: u16| {
            SendMessageW(hwnd, WM_KEYDOWN, usize::from(k), 0);
            repaint();
        };
        let hold = |k: u16, on: bool| {
            let mut keys = [0u8; 256];
            GetKeyboardState(keys.as_mut_ptr());
            keys[usize::from(k)] = if on { 0x80 } else { 0 };
            SetKeyboardState(keys.as_ptr());
        };

        down(left);
        up(left);
        assert!(with_ui(|ui| ui.efocus).unwrap());
        typed("mouse sens");
        is("mouse sens", "", 10);
        with_ui(|ui| ui.search.leave());

        // A click puts the caret where it is, far right and far left.
        down(area.right - 60);
        up(area.right - 60);
        is("mouse sens", "", 10);
        with_ui(|ui| ui.search.leave());
        down(left);
        up(left);
        is("mouse sens", "", 0);

        // A double click selects all; typing replaces it.
        down(left + 30);
        up(left + 30);
        down(left + 30);
        up(left + 30);
        is("mouse sens", "mouse sens", 10);
        typed("pad");
        is("pad", "", 3);

        // A drag selects, also past both ends of the box.
        with_ui(|ui| ui.search.leave());
        down(area.right - 60);
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, point(0, y + 200));
        up(0);
        is("pad", "pad", 0);
        SendMessageW(hwnd, WM_MOUSEMOVE, 0, point(area.right, y));
        is("pad", "pad", 0);

        // Arrows, Shift, Home, End, Delete.
        key(VK_END);
        key(VK_LEFT);
        is("pad", "", 2);
        hold(VK_SHIFT, true);
        key(VK_HOME);
        is("pad", "pa", 0);
        key(VK_END);
        is("pad", "d", 3);
        key(VK_LEFT);
        is("pad", "", 2);
        hold(VK_SHIFT, false);
        key(VK_HOME);
        key(VK_DELETE);
        is("ad", "", 0);
        hold(VK_CONTROL, true);
        key(VK_DELETE);
        is("", "", 0);
        hold(VK_CONTROL, false);

        // Ctrl+A then Backspace; Escape leaves the box.
        typed("abc\u{1}");
        is("abc", "abc", 3);
        typed("\u{8}");
        is("", "", 0);
        typed("x\u{1b}");
        assert!(!with_ui(|ui| ui.efocus).unwrap());
        typed("y");
        is("x", "", 1);

        // A long text keeps the caret inside the box.
        down(left);
        up(left);
        typed(&" long".repeat(40));
        let shot = with_ui(|ui| ui.search.field.len()).unwrap();
        assert!(shot > 150);

        UI.with(|u| *u.borrow_mut() = None);
        DestroyWindow(hwnd);
    }
}

#[test]
fn the_log_follows_the_two_files() {
    let dir = std::env::temp_dir().join(format!("vig-logs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("play.log"), "out 1\n").unwrap();
    std::fs::write(dir.join("play.log.err"), "err 1\n").unwrap();
    let mut ui = test_ui(1.0);
    ui.log.set_rows(10);
    assert!(wsaves::follow(&mut ui, &dir, false));
    assert!(!wsaves::follow(&mut ui, &dir, false));
    std::fs::write(dir.join("play.log"), "out 1\nout 2\nlast words").unwrap();
    assert!(wsaves::follow(&mut ui, &dir, true));
    assert_eq!(ui.log.visible().map(String::as_str).collect::<Vec<_>>(), ["out 1", "err 1", "out 2", "last words"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Read-only, on the PC it runs on.
#[test]
#[ignore]
fn this_pc_adapters() {
    let adapters = startup::adapter_list();
    println!("{adapters:?}");
    println!("offered: {} MiB", super::heap::recommended(super::heap::card_mib(&startup::adapters(), None)));
}

/// Writes a picture as `name`.bmp where `VIGILANTE_TEST_SHOTS` says; rows top first.
fn save_bmp(name: &str, w: i32, h: i32, pixels: &[u32]) {
    let Some(out) = std::env::var_os("VIGILANTE_TEST_SHOTS") else { return };
    let size = pixels.len() * 4;
    let mut file = b"BM".to_vec();
    for v in [(54 + size) as u32, 0, 54, 40, w as u32, (-h) as u32, 1 | 32 << 16, 0, size as u32, 0, 0, 0, 0] {
        file.extend_from_slice(&v.to_le_bytes());
    }
    for p in pixels {
        file.extend_from_slice(&p.to_le_bytes());
    }
    std::fs::write(std::path::Path::new(&out).join(format!("{name}.bmp")), file).unwrap();
}

/// The last box or list presented, laid over the launcher's header colour as it would lie.
fn save_face(name: &str) -> (i32, i32, Vec<u32>) {
    let (w, h, mut pixels) = wframe_face();
    assert!(w > 0 && !pixels.is_empty(), "{name}: nothing presented");
    let under = theme::TITLE_BAND;
    for p in &mut pixels {
        let keep = 255 - (*p >> 24);
        let mix = |shift: u32, u: u8| (((*p >> shift) & 0xFF) + u32::from(u) * keep / 255).min(255) << shift;
        *p = 0xFF00_0000 | mix(16, under.0) | mix(8, under.1) | mix(0, under.2);
    }
    save_bmp(name, w, h, &pixels);
    (w, h, pixels)
}

fn wframe_face() -> (i32, i32, Vec<u32>) {
    super::aa::LAST_FACE.with(|f| f.borrow().clone())
}

/// A layered window that is never shown, for a box to paint itself into.
fn off_screen(scale: f32, w: i32, h: i32) -> HWND {
    let s = |v: i32| (v as f32 * scale).round() as i32;
    // SAFETY: a system class; the strings live through the call.
    let hwnd = unsafe { CreateWindowExW(WS_EX_LAYERED, wide("STATIC").as_ptr(), null(), WS_POPUP, 0, 0, s(w), s(h), null_mut(), null_mut(), GetModuleHandleW(null()), null()) };
    assert!(!hwnd.is_null());
    hwnd
}

#[test]
fn every_box_has_the_frame() {
    for scale in [1.0f32, 1.5] {
        let pct = (scale * 100.0) as i32;
        UI.with(|u| *u.borrow_mut() = Some(test_ui(scale)));
        let band = (wframe::BAR as f32 * scale) as i32;
        // The band drags, the close button and the body do not.
        let checked = |hwnd: HWND, w: i32| {
            let s = |v: i32| (v as f32 * scale).round() as i32;
            assert_eq!(wframe::message(hwnd, WM_NCHITTEST, point(s(100), band / 2)), Some(HTCAPTION as LRESULT));
            assert_eq!(wframe::message(hwnd, WM_NCHITTEST, point(s(w - 20), band / 2)), Some(HTCLIENT as LRESULT));
            assert_eq!(wframe::message(hwnd, WM_NCHITTEST, point(s(100), band + 10)), Some(HTCLIENT as LRESULT));
        };
        // Square corners and a whole edge: the face is solid to its last pixel.
        let solid = |name: &str| {
            let (w, h, raw) = wframe_face();
            for at in [0, w - 1, (h - 1) * w, h * w - 1, w / 2, (h / 2) * w] {
                assert_eq!(raw[at as usize] >> 24, 255, "{name}: the edge is see-through at {at}");
            }
            save_face(&format!("box-{name}-{pct}"));
        };

        let hwnd = off_screen(scale, 480, 190);
        assert_eq!(msgbox::preview(hwnd, "Some components for your card are missing (about 96 MB). Download them now?", "Install components", 0x3 | 0x20, 44), Some(2));
        checked(hwnd, 480);
        solid("question");
        let hwnd = off_screen(scale, 480, 300);
        assert_eq!(msgbox::preview(hwnd, &wruntime::question(), "Visual C++ runtime", 0x4 | 0x20, 150), Some(7));
        solid("runtime");
        let hwnd = off_screen(scale, 480, 230);
        assert!(prompt::preview(hwnd, "VIGILANTE_CONTROLS", "values: auto, mnk, pad (default auto)"));
        solid("prompt");
        let hwnd = off_screen(scale, 500, 150);
        updatebox::preview(hwnd);
        solid("progress");
        let hwnd = off_screen(scale, 500, 214);
        assert_eq!(prewarm::preview(hwnd), Some(prewarm::Outcome::Cancel));
        solid("prewarm");
        let hwnd = off_screen(scale, 640, 520);
        files::preview(hwnd);
        solid("files");
        let hwnd = off_screen(scale, 300, 12 + 30 * 3);
        popup::preview(hwnd, &["NVIDIA GeForce RTX 4070", "Intel(R) UHD Graphics 770", "Automatic"]);
        save_face(&format!("dropdown-{pct}"));
        UI.with(|u| *u.borrow_mut() = None);
    }
}

/// How far a pixel is from a colour, summed over the three channels.
fn apart(p: u32, c: (u8, u8, u8)) -> u32 {
    let d = |shift: u32, v: u8| ((p >> shift) & 0xFF).abs_diff(u32::from(v));
    d(16, c.0) + d(8, c.1) + d(0, c.2)
}

/// The columns between `from` and `to` that hold something other than `ground` in the rows given,
/// as runs: spaces narrower than `join` do not part them.
fn runs((w, picture): &(i32, Vec<u32>), (from, to): (i32, i32), rows: std::ops::Range<i32>, ground: (u8, u8, u8), join: i32) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for x in from..to {
        if !rows.clone().any(|y| apart(picture[(y * w + x) as usize], ground) > 60) {
            continue;
        }
        match out.last_mut() {
            Some(run) if x - run.1 <= join => run.1 = x + 1,
            _ => out.push((x, x + 1)),
        }
    }
    out
}

#[test]
fn the_tabs_are_evenly_spaced_and_underlined_by_their_words() {
    // The words are measured in English: a test that sets another language waits its turn.
    let _turn = super::super::i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    super::super::i18n::set(super::super::i18n::Lang::En);
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        let s = |v: i32| (v as f32 * scale).round() as i32;
        for (page, _) in PAGES {
            let mut ui = list_ui(scale, page);
            let shot = shoot(&mut ui, &format!("tabs-{pct}-{}", page as i32));
            let words = runs(&shot, (s(200), s(1230)), s(10)..s(TOP - 10), theme::TITLE_BAND, s(20));
            assert_eq!(words.len(), PAGES.len(), "{scale}: {words:?}");
            let gaps: Vec<i32> = words.windows(2).map(|p| p[1].0 - p[0].1).collect();
            let (least, most) = (*gaps.iter().min().unwrap(), *gaps.iter().max().unwrap());
            assert!(most - least <= 2, "{scale}: uneven spaces {gaps:?}");
            let row = (s(TOP) - s(4) + s(TOP) - s(1)) / 2;
            let line = runs(&shot, (s(190), s(1230)), row..row + 1, theme::TITLE_BAND, 1);
            assert_eq!(line.len(), 1, "{scale}: {line:?}");
            let n = PAGES.iter().position(|p| p.0 == page).unwrap();
            let (a, b) = (line[0], words[n]);
            assert!((a.0 - b.0).abs() <= 2 && (a.1 - b.1).abs() <= 2, "{scale} tab {n}: line {a:?} under word {b:?}");
            if scale == 1.0 && n == 0 {
                println!("spaces between the words at 100%: {gaps:?}");
            }
            // The mouse has the word and half of each space.
            let hit = rect_for(&ui, Action::Tab(page)).unwrap();
            assert!(hit.left < b.0 - s(10) && hit.right > b.1 + s(10), "{scale} tab {n}");
        }
    }
}

#[test]
fn the_chosen_items_stripe_runs_its_whole_left_edge() {
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        let mut ui = list_ui(scale, Page::Settings);
        ui.group = 1;
        let (w, picture) = shoot(&mut ui, &format!("sidebar-{pct}"));
        let r = rect_for(&ui, Action::Group(1)).unwrap();
        for y in [r.top, (r.top + r.bottom) / 2, r.bottom] {
            let p = picture[(y * w + r.left) as usize];
            assert!(apart(p, theme::BACKGROUND) > 150 && apart(p, theme::SELECTED_BAND) > 100, "{scale}: no stripe at {y}: {p:06x}");
        }
        // The right corners stay round: the corner pixel is not the item's colour.
        let corner = picture[(r.top * w + r.right) as usize];
        assert!(apart(corner, theme::BACKGROUND) < 20, "{scale}: square right corner");
        for page in [Page::Profiles, Page::Saves] {
            ui.page = page;
            shoot(&mut ui, &format!("list-{pct}-{}", page as i32));
        }
    }
}

#[test]
fn the_resolution_list_marks_the_wide_sizes() {
    let item = (0..vg_game::settings::SETTINGS.len()).find(|&i| vg_game::settings::SETTINGS[i].key == "resolution").unwrap();
    let shown = layout::Item::Setting(item).options();
    assert!(shown.iter().any(|s| s == "3440x1440 (experimental)"));
    assert!(shown.iter().any(|s| s == "2560x1440"));
    for scale in [1.0f32, 1.5] {
        UI.with(|u| *u.borrow_mut() = Some(test_ui(scale)));
        let hwnd = off_screen(scale, 300, 12 + 30 * shown.len() as i32);
        popup::preview(hwnd, &shown.iter().map(String::as_str).collect::<Vec<_>>());
        save_face(&format!("resolutions-{}", (scale * 100.0) as i32));
        UI.with(|u| *u.borrow_mut() = None);
    }
}

#[test]
fn the_mods_page_switches_a_mod_for_the_profile_only() {
    use super::super::modlist::{self, MODS};
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        let mut ui = list_ui(scale, Page::Mods);
        shoot(&mut ui, &format!("mods-off-{pct}"));
        // Off: both halves of the switch, every setting, the link and the file react.
        assert!(rect_for(&ui, Action::ModSwitch(0, true)).is_some());
        assert!(rect_for(&ui, Action::ModLink(0)).is_some() && rect_for(&ui, Action::ModFile(0)).is_some());
        for (i, s) in MODS[0].settings.iter().enumerate() {
            let a = match s.kind {
                modlist::Kind::Switch { default } => Action::ModSet(0, i, !default),
                modlist::Kind::Choice { .. } | modlist::Kind::Named { .. } => Action::ModDrop(0, i),
            };
            let r = rect_for(&ui, a).unwrap();
            assert!(r.bottom < rect_for(&ui, Action::ModFile(0)).unwrap().top, "{}", s.label);
        }
        let env = &mut ui.profiles[0].profile.env;
        modlist::set_on(env, &MODS[0], true);
        env.insert("VIGILANTE_TRUEKEYS_SENS".into(), "1.5".into());
        shoot(&mut ui, &format!("mods-on-{pct}"));
        // Every other mod's page has its switch and its link; one without a settings file offers none.
        for (n, m) in MODS.iter().enumerate().skip(1) {
            ui.msel = n;
            shoot(&mut ui, &format!("mods-{}-{pct}", m.name.to_lowercase()));
            assert!(rect_for(&ui, Action::ModSwitch(n, true)).is_some(), "{}", m.name);
            assert!(rect_for(&ui, Action::ModLink(n)).is_some(), "{}", m.name);
            assert_eq!(rect_for(&ui, Action::ModFile(n)).is_some(), m.file.is_some(), "{}", m.name);
        }
    }
    // With no profile there is nothing to switch.
    let mut ui = list_ui(1.0, Page::Mods);
    ui.profiles.clear();
    ui.sel = None;
    shoot(&mut ui, "unused");
    assert!(rect_for(&ui, Action::ModSwitch(0, true)).is_none());
}

/// The VISE entry painted in English and French at two scales, in every state of its files: the
/// switch, the Get button (only when there is something to get), the link and the settings are
/// there, and the settings stay above the note at the foot of the page.
#[test]
fn the_vise_row_paints_in_every_state_in_english_and_french() {
    use super::super::i18n::{self, Lang};
    use super::super::modlist::MODS;
    use super::super::vise_install::Status;
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let n = MODS.iter().position(|m| m.name == "VISE").expect("VISE is listed");
    for lang in [Lang::En, Lang::Fr] {
        i18n::set(lang);
        for scale in [1.0f32, 1.5] {
            let pct = (scale * 100.0) as i32;
            for (tag, st) in [("none", Status::NotInstalled), ("in", Status::Installed("0.3.2".into())), ("upd", Status::Update("0.3.1".into())), ("foreign", Status::Foreign), ("changed", Status::Changed("vise_core.dll".into()))] {
                let mut ui = list_ui(scale, Page::Mods);
                ui.msel = n;
                ui.vise = st.clone();
                shoot(&mut ui, &format!("vise-{lang:?}-{pct}-{tag}"));
                assert!(rect_for(&ui, Action::ModSwitch(n, true)).is_some() && rect_for(&ui, Action::ModLink(n)).is_some(), "{tag}");
                // A button that is off is drawn but takes no click: it has no hit rect.
                let get = rect_for(&ui, Action::ModGet(n));
                assert_eq!(get.is_some(), matches!(st, Status::NotInstalled | Status::Update(_)), "{tag}");
                let get = get.unwrap_or(RECT { left: -9, top: -9, right: -8, bottom: -8 });
                let sw = rect_for(&ui, Action::ModSwitch(n, true)).unwrap();
                assert!(!overlap(get, sw), "{lang:?} {pct} {tag}: Get over the switch");
                for (i, s) in MODS[n].settings.iter().enumerate() {
                    let a = match s.kind {
                        super::super::modlist::Kind::Switch { default } => Action::ModSet(n, i, !default),
                        _ => Action::ModDrop(n, i),
                    };
                    let r = rect_for(&ui, a).unwrap_or_else(|| panic!("{} has no control", s.label));
                    assert!(!overlap(r, get), "{}: setting over Get", s.label);
                }
            }
        }
    }
    i18n::set(Lang::En);
}

/// Nothing of the banner's picture shows outside the rounded border, in any corner, and inside
/// it the picture is drawn pixel for pixel.
#[test]
fn the_banner_stays_inside_its_rounded_corners() {
    for scale in SCALES {
        let mut ui = test_ui(scale);
        let name = format!("banner-corners-{}", (scale * 100.0) as i32);
        let (w, picture) = shoot(&mut ui, &name);
        let s = |v: i32| (v as f32 * scale).round() as i32;
        let br = RECT { left: s(28), top: s(70), right: s(W - 28), bottom: s(70 + 380 + H - 720) };
        let (pw, ph, px) = ui.banner.as_ref().expect("the banner was drawn");
        assert_eq!((*pw, *ph), (br.right - br.left + 1, br.bottom - br.top + 1), "{scale}");
        let at = |x: i32, y: i32| picture[(y * w + x) as usize] & 0x00FF_FFFF;
        let (r, g, b) = theme::BACKGROUND;
        let behind = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
        let rad = s(12);
        // The corner squares: past the arc there is only the page.
        let mut outside = 0;
        for (left, top) in [(true, true), (false, true), (true, false), (false, false)] {
            // The middle of the arc, in the coordinates in which pixel (i, j) has its middle at (i + 0.5, j + 0.5).
            let cx = if left { br.left + rad } else { br.right - rad } as f32 + 0.5;
            let cy = if top { br.top + rad } else { br.bottom - rad } as f32 + 0.5;
            for dy in 0..=rad {
                for dx in 0..=rad {
                    let x = if left { br.left + dx } else { br.right - dx };
                    let y = if top { br.top + dy } else { br.bottom - dy };
                    if (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) > rad as f32 + 1.25 {
                        assert_eq!(at(x, y), behind, "{scale}: pixel {x},{y} past the corner");
                        outside += 1;
                    }
                }
            }
        }
        assert!(outside >= 4, "{scale}: {outside}");
        for (dx, dy) in [(rad + 5, 3), (3, rad + 5), (*pw - rad - 6, *ph - 4), (*pw - 4, *ph - rad - 6)] {
            assert_eq!(at(br.left + dx, br.top + dy), px[(dy * pw + dx) as usize], "{scale}: the picture at {dx},{dy}");
        }
    }
}

/// The update button and the language box are as wide as their words: in every language they stay apart,
/// clear of the skip boxes, and their words are not cut.
#[test]
fn the_update_button_and_language_box_fit_their_words_in_every_language() {
    use super::super::i18n::{self, Lang};
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for lang in [Lang::En, Lang::Fr, Lang::Es, Lang::De, Lang::Ru] {
        i18n::set(lang);
        for scale in SCALES {
            let mut ui = test_ui(scale);
            shoot(&mut ui, &format!("play-{lang:?}-{}", (scale * 100.0) as i32));
            let up = rect_for(&ui, Action::UpdateCheck).unwrap();
            let lg = rect_for(&ui, Action::LangDrop).unwrap();
            let skip = rect_for(&ui, Action::SkipLauncher).unwrap();
            assert!(!overlap(up, lg) && up.right < lg.left, "{lang:?} {scale}: the button and the box meet");
            assert!(lg.right < skip.left, "{lang:?} {scale}: the box reaches the skip boxes");
        }
    }
    i18n::set(Lang::En);
}

/// The two pills in the banner's corner: the space to the banner's left edge, to its bottom edge and
/// between the pills is the same, at every scale and with a long card name; the card pill opens the list.
#[test]
fn the_two_pills_sit_in_the_banner_corner_with_one_margin() {
    use super::super::i18n::{self, Lang};
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for lang in [Lang::En, Lang::Fr, Lang::De] {
        i18n::set(lang);
        for long in [false, true] {
            for scale in SCALES {
                let mut ui = test_ui(scale);
                if long {
                    ui.adapters[0] = vg_gpu::adapters::Adapter::new("NVIDIA GeForce RTX 4070 Ti SUPER Founders Edition Special Long Name 16GB", vg_gpu::adapters::NVIDIA, vg_gpu::adapters::Kind::Hardware);
                    ui.gpu = "NVIDIA GeForce RTX 4070 Ti SUPER Founders Edition Special Long Name 16GB".to_owned();
                }
                shoot(&mut ui, &format!("pills-{lang:?}-{}-{}", long as i32, (scale * 100.0) as i32));
                let gpu = rect_for(&ui, Action::GpuChip).expect("the card pill is on the PLAY page");
                let prof = rect_for(&ui, Action::ProfileChip).unwrap();
                let banner_left = (28.0 * scale).round() as i32;
                let (left, between) = (prof.left - banner_left, prof.top - gpu.bottom);
                assert_eq!(gpu.left, prof.left, "{lang:?} {scale}: same left edge");
                let bottom = {
                    let by = 70.0 * scale;
                    let bh = (380 + (H - 720)) as f32 * scale;
                    (by + bh).round() as i32 - prof.bottom
                };
                for (what, v) in [("left", left), ("between", between)] {
                    assert!((v - bottom).abs() <= 2, "{lang:?} {scale} long={long}: {what} {v} vs bottom {bottom}");
                }
                assert!(gpu.right <= (28.0 * scale).round() as i32 + ((W - 56) as f32 * scale) as i32, "{lang:?} {scale}: the pill leaves the banner");
            }
        }
    }
    i18n::set(Lang::En);
}

/// Sessions made by hand for the page (never real logs).
fn fake_sessions(ui: &mut Ui, n: usize) {
    use super::super::sessions::{Point, Session, Summary};
    for i in 0..n {
        let series: Vec<Point> = (0..120).map(|k| Point { t: k as f32 * 5.0, fps: if k < 6 { 60.0 } else { 38.0 + 12.0 * ((k as f32 / 9.0).sin()) + (i % 5) as f32 }, draws: if k < 6 { 3.0 } else { 6500.0 }, play: k >= 6 }).collect();
        let summary = Summary {
            name: format!("vigilante-profile-20261209-{:02}{:02}00.log", 23 - (i / 60) % 24, 59 - i % 60),
            start: 1_796_833_000 - i as i64 * 3600,
            duration: 600.0 + i as f64 * 37.0,
            play: 570.0,
            frames: 22_000,
            avg_fps: Some(38.4 + i as f64 * 0.1),
            min_fps: Some(25.5),
            max_fps: Some(50.9),
            median_ms: Some(25.9),
            p95_ms: Some(31.2),
            p99_ms: Some(48.7),
            worst_ms: Some(212.4),
            draws_median: Some(6500.0),
            build: "2.2.6".to_owned(),
            width: 2560,
            height: 1440,
            upscaler: "DLSS".to_owned(),
            card_budget_mb: 10240,
            adapter: "NVIDIA GeForce RTX 4070".to_owned(),
            truekeys: true,
            series,
        };
        ui.sess.push(Session { summary, profile: (i % 3 != 2).then(|| "T91 scoped DropIt-match".to_owned()) });
    }
}

/// The SESSIONS page painted in English and French at two scales: the buttons and the list are where
/// the layout says, the graph is as tall as the panel allows, a long list scrolls with the bar, and
/// the page with no sessions says so.
#[test]
fn the_sessions_page_paints_in_english_and_french() {
    use super::super::i18n::{self, Lang};
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let lay = wsessions::layout();
    for lang in [Lang::En, Lang::Fr] {
        i18n::set(lang);
        for scale in [1.0f32, 1.5] {
            let pct = (scale * 100.0) as i32;
            let mut ui = test_ui(scale);
            ui.page = Page::Sessions;
            shoot(&mut ui, &format!("sessions-{lang:?}-{pct}-empty"));
            assert!(rect_for(&ui, Action::SessRow(0)).is_none() && rect_for(&ui, Action::SessOpenLog).is_none());
            fake_sessions(&mut ui, 40);
            shoot(&mut ui, &format!("sessions-{lang:?}-{pct}"));
            let row = rect_for(&ui, Action::SessRow(0)).expect("the first row");
            assert_eq!(row.left, (lay.list.x as f32 * scale).round() as i32);
            // The log button is off (no hit) while the log file is not there; the copy button is on.
            assert!(rect_for(&ui, Action::SessOpenLog).is_none());
            let copy = rect_for(&ui, Action::SessCopy).expect("the copy button");
            assert_eq!(copy.left, ((lay.buttons[1].x as f32) * scale).round() as i32);
            assert!(ui.bar.is_some(), "a long list has the launcher's scrollbar");
            // Scrolled to the end: the last row is on show, and a row in the middle can be chosen.
            ui.sess_scroll = 1_000_000;
            shoot(&mut ui, &format!("sessions-{lang:?}-{pct}-end"));
            assert!(rect_for(&ui, Action::SessRow(39)).is_some() && rect_for(&ui, Action::SessRow(0)).is_none());
            wsessions::choose(&mut ui, 39);
            shoot(&mut ui, &format!("sessions-{lang:?}-{pct}-chosen"));
            assert_eq!(ui.sess_sel.as_deref(), Some(ui.sess[39].summary.name.as_str()));
        }
    }
    i18n::set(Lang::En);
}

#[test]
fn the_sessions_tab_is_in_the_bar_and_the_tabs_still_fit() {
    assert_eq!(PAGES.last().map(|p| p.0), Some(Page::Sessions));
    for scale in SCALES {
        let mut ui = test_ui(scale);
        ui.page = Page::Sessions;
        shoot(&mut ui, "sessions-tabs");
        let last = rect_for(&ui, Action::Tab(Page::Sessions)).expect("the tab");
        let close = rect_for(&ui, Action::Minimize).unwrap();
        assert!(last.right <= close.left, "{scale}: the tabs reach the window buttons");
    }
}

/// A profile with the unlocker option on; the group and row it is in (and that group is shown).
fn mfg_on(ui: &mut Ui) -> (usize, usize) {
    let s = start("mfg_unlocker").unwrap();
    ui.profiles[0].profile.set_start(s, s.values[1].0);
    let gi = ui.groups.iter().position(|g| g.items.iter().any(|i| i.is_mfg())).expect("the option is in a group");
    ui.group = gi;
    (gi, ui.groups[gi].items.iter().position(|i| i.is_mfg()).unwrap())
}

#[test]
fn the_mfg_unlocker_row_shows_each_state_on_the_setup_page_in_english_and_french() {
    use super::super::i18n::{self, Lang};
    use super::super::mfg::Status;
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let n = super::super::setup::COMPONENTS.iter().position(|c| c.id == "mfg").expect("the row");
    for lang in [Lang::En, Lang::Fr] {
        i18n::set(lang);
        for scale in [1.0, 1.5] {
            let pct = (scale * 100.0) as i32;
            for (state, name) in [(Status::NotInstalled, "none"), (Status::Pinned("C:/x/winmm.dll".into()), "pinned"), (Status::Other("C:/x/winmm.dll".into()), "other")] {
                let mut ui = list_ui(scale, Page::Setup);
                ui.sscroll = 10_000;
                ui.mfg = state;
                shoot(&mut ui, &format!("setup-mfg-{lang:?}-{pct}-{name}"));
                let button = rect_for(&ui, Action::Install(n)).unwrap_or_else(|| panic!("{lang:?} {scale} {name}: no button on the row"));
                let (w, h) = ((W as f32 * scale).round() as i32, (H as f32 * scale).round() as i32);
                assert!(button.left >= 0 && button.right <= w && button.bottom <= h - (FOOT as f32 * scale) as i32, "{lang:?} {scale} {name}: the button is off the window");
                // The row is the last: none of the others is on it.
                for other in 0..n {
                    if let Some(r) = rect_for(&ui, Action::Install(other)) {
                        assert!(!overlap(r, button), "{lang:?} {scale} {name}: row {other} on the MFG row");
                    }
                }
            }
        }
    }
    i18n::set(Lang::En);
}

#[test]
fn the_cache_archive_row_shows_each_state_with_its_own_buttons_in_english_and_french() {
    use crate::archive_migrate::Proposal;
    use super::super::i18n::{self, Lang};
    use super::super::migrate::Phase;
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let proposal = Proposal {
        files: 630_000,
        shaders: 430_000,
        blobs: 200_000,
        bytes: 33_000_000_000,
        migrate_s: 550.0,
        rebuild_s: 7000.0,
        other: vec![("shaders".into(), 400_000, vec!["3.1.0".into()])],
    };
    let phases: Vec<(&str, Phase, &[Action], &[Action])> = vec![
        ("scanning", Phase::Scanning, &[], &[Action::MigStart, Action::MigCancel, Action::MigScan]),
        ("ready", Phase::Ready(proposal), &[Action::MigStart, Action::MigScan], &[Action::MigCancel]),
        ("uptodate", Phase::UpToDate { archives: 2, loose: 10 }, &[Action::MigScan], &[Action::MigStart, Action::MigCancel]),
        ("running", Phase::Running, &[Action::MigCancel], &[Action::MigStart, Action::MigScan]),
        ("done", Phase::Done { added: 629_000, skipped: 12 }, &[Action::MigScan], &[Action::MigStart, Action::MigCancel]),
        ("stopped", Phase::Stopped, &[Action::MigScan], &[Action::MigStart, Action::MigCancel]),
        ("failed", Phase::Failed("not enough room".into()), &[Action::MigScan], &[Action::MigStart, Action::MigCancel]),
    ];
    for lang in [Lang::En, Lang::Fr] {
        i18n::set(lang);
        for scale in [1.0, 1.5] {
            let pct = (scale * 100.0) as i32;
            for (name, phase, shown, hidden) in &phases {
                let mut ui = list_ui(scale, Page::Setup);
                ui.sscroll = 10_000;
                ui.mig.phase = phase.clone();
                shoot(&mut ui, &format!("setup-archive-{lang:?}-{pct}-{name}"));
                let (w, h) = ((W as f32 * scale).round() as i32, (H as f32 * scale).round() as i32);
                for a in *shown {
                    let r = rect_for(&ui, *a).unwrap_or_else(|| panic!("{lang:?} {scale} {name}: no {a:?} button"));
                    assert!(r.left >= 0 && r.right <= w && r.bottom <= h - (FOOT as f32 * scale) as i32, "{lang:?} {scale} {name}: {a:?} is off the window");
                }
                for a in *hidden {
                    assert!(rect_for(&ui, *a).is_none(), "{lang:?} {scale} {name}: {a:?} should not be there");
                }
                if let (Some(a), Some(b)) = (rect_for(&ui, Action::MigStart), rect_for(&ui, Action::MigScan)) {
                    assert!(!overlap(a, b), "{lang:?} {scale} {name}: the two buttons overlap");
                }
            }
        }
    }
    i18n::set(Lang::En);
}

#[test]
fn turning_the_unlocker_on_without_its_file_shows_the_hint_and_only_then() {
    use super::super::i18n::{self, Lang};
    use super::super::mfg::Status;
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for lang in [Lang::En, Lang::Fr] {
        i18n::set(lang);
        for scale in [1.0, 1.5] {
            let pct = (scale * 100.0) as i32;
            let mut ui = list_ui(scale, Page::Settings);
            let item = ui.groups.iter().flat_map(|g| g.items.iter()).copied().find(|i| i.is_mfg()).unwrap();
            // Off: no hint.
            assert!(!ui.mfg_hint(item, &ui.profiles[0].profile.clone()));
            let (gi, i) = mfg_on(&mut ui);
            let profile = ui.profiles[0].profile.clone();
            assert!(ui.mfg_hint(item, &profile), "on, nothing installed");
            shoot(&mut ui, &format!("settings-mfg-{lang:?}-{pct}-hint"));
            assert!(rect_for(&ui, Action::Seg(gi, i, true)).is_some(), "the switch is still there");
            // A file in place, whichever it is: nothing to say.
            ui.mfg = Status::Pinned("C:/x/winmm.dll".into());
            assert!(!ui.mfg_hint(item, &profile));
            shoot(&mut ui, &format!("settings-mfg-{lang:?}-{pct}-installed"));
            ui.mfg = Status::Other("C:/x/winmm.dll".into());
            assert!(!ui.mfg_hint(item, &profile));
            // Its own DLL named in the profile: the layer loads that one.
            ui.mfg = Status::NotInstalled;
            ui.profiles[0].profile.env.insert("VIGILANTE_MFG_UNLOCKER_DLL".to_owned(), "D:/mine/winmm.dll".to_owned());
            assert!(!ui.mfg_hint(item, &ui.profiles[0].profile.clone()));
        }
    }
    i18n::set(Lang::En);
}

#[test]
fn the_unlocker_texts_are_translated_whole_and_say_what_they_must() {
    use super::super::i18n::{self, Lang};
    use super::super::mfg::{self, PIN};
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // The question names what is fetched, from where, how big, and that it is checked; in step with the pin.
    for text in [wsetup::ASK_FRESH, wsetup::ASK_HINT, wsetup::ASK_REPLACE, wsetup::THERE] {
        assert!(text.contains(&format!("v{}", mfg::VERSION)), "{text}");
    }
    assert!(wsetup::ASK_FRESH.contains(PIN.url) && wsetup::ASK_FRESH.contains("SHA-256") && wsetup::ASK_FRESH.contains("MIT") && wsetup::ASK_FRESH.contains("Intel"));
    assert!(wsetup::ASK_FRESH.contains(&format!("about {} MB", mfg::MB)) && wsetup::ASK_HINT.contains(&format!("about {} MB", mfg::MB)));
    assert!(wsetup::ASK_FRESH.contains("%LOCALAPPDATA%\\VIgilante\\mfg\\winmm.dll"));
    let refusals = [
        mfg::Refused::Size { what: "x", got: 100, expected: 5_365_303 }.to_string(),
        mfg::Refused::Hash { what: "x", got: "ab".repeat(32), expected: PIN.zip_sha256.to_owned() }.to_string(),
    ];
    let about = start("mfg_unlocker").unwrap().about;
    let component = super::super::setup::COMPONENTS.iter().find(|c| c.id == "mfg").unwrap();
    let english: Vec<&str> = [wsetup::ASK_FRESH, wsetup::ASK_REPLACE, wsetup::BLOCKED, wsetup::THERE, wsetup::ASK_HINT, about, component.name, component.about, "Not installed yet: the SETUP page downloads MFG Unlocker.", "Not installed", "Another file in use", "Download", "Replace"]
        .into_iter()
        .chain(refusals.iter().map(String::as_str))
        .collect();
    for lang in [Lang::Fr, Lang::Es, Lang::De, Lang::Ru] {
        i18n::set(lang);
        for text in &english {
            let shown = i18n::tr(text);
            assert_ne!(shown, *text, "{lang:?}: not translated: {text}");
        }
        let ask = i18n::tr(wsetup::ASK_FRESH);
        assert!(ask.contains(PIN.url) && ask.contains("v1.7.3") && ask.contains("%LOCALAPPDATA%\\VIgilante\\mfg\\winmm.dll"), "{lang:?}");
        // The numbers of a refusal come through.
        assert!(i18n::tr(&refusals[0]).contains("5365303") && i18n::tr(&refusals[0]).contains("100"), "{lang:?}");
        assert!(i18n::tr(&refusals[1]).contains(&"ab".repeat(8)), "{lang:?}");
    }
    i18n::set(Lang::En);
}

#[test]
fn the_option_text_tells_what_it_is_and_claims_no_benefit_it_cannot_back() {
    let s = start("mfg_unlocker").unwrap();
    for word in ["third-party", "MIT", "dashdogy", "RTX 20 and 30", "Not needed where the game already lists DLSS frame generation", "SETUP page", "Not tested with VIgilante", "VIGILANTE_MFG_UNLOCKER=1"] {
        assert!(s.about.contains(word), "{word}: {}", s.about);
    }
    assert!(!s.about.contains("LARP_"), "visible text uses VIGILANTE_ names");
}

/// Runs `f` on a state that lives in the window's thread-local, as a click finds it, and gives it back.
fn with_state<R>(mut ui: Ui, f: impl FnOnce() -> R) -> (Ui, R) {
    ui.hits.clear();
    UI.with(|u| *u.borrow_mut() = Some(ui));
    let r = f();
    let ui = UI.with(|u| u.borrow_mut().take()).unwrap();
    (ui, r)
}

/// A state with a real profile "p" in a folder of its own, so that a click can save it. The folder is
/// `tag` and the process, and goes away with the returned guard's name given to `clean`.
fn store_ui(scale: f32, tag: &str) -> (Ui, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("vig-basics-{tag}-{}-{}", std::process::id(), (scale * 100.0) as i32));
    let _ = std::fs::remove_dir_all(&dir);
    let mut ui = test_ui(scale);
    ui.store = ProfileStore::new(&dir);
    ui.store.create(Profile::new("p")).unwrap();
    ui.reload(Some("p"));
    ui.page = Page::Settings;
    (ui, dir)
}

fn basics_row(ui: &Ui, key: &str) -> (usize, usize) {
    let at = ui.groups[0].items.iter().position(|i| i.key() == Some(key) || matches!(i, Item::Start(n) if STARTS[*n].key == key)).unwrap_or_else(|| panic!("{key}"));
    (0, at)
}

fn home_row(ui: &Ui, key: &str) -> (usize, usize) {
    let item = ui.groups[0].items[basics_row(ui, key).1];
    let g = layout::home_group(&ui.groups, item).unwrap();
    (g, ui.groups[g].items.iter().position(|i| *i == item).unwrap())
}

#[test]
fn basics_is_the_first_group_and_the_six_groups_clear_the_help_panel_at_every_scale() {
    for scale in SCALES {
        let pct = (scale * 100.0) as i32;
        let mut ui = list_ui(scale, Page::Settings);
        assert_eq!(ui.group, 0);
        assert_eq!(ui.groups[0].name, "Basics");
        assert_eq!(ui.groups.len(), 6);
        shoot(&mut ui, &format!("basics-top-{pct}"));
        let rects: Vec<RECT> = (0..6).map(|n| rect_for(&ui, Action::Group(n)).unwrap_or_else(|| panic!("{scale}: group {n}"))).collect();
        for pair in rects.windows(2) {
            assert!(!overlap(pair[0], pair[1]), "{scale}: two groups overlap");
        }
        // The help panel starts under the sixth group.
        let help_top = ((70 + 6 * 44 + 6) as f32 * scale).round() as i32;
        assert!(rects[5].bottom <= help_top, "{scale}: the sixth group is on the help panel");
        // Every row of the page the list has is in the standard height (no per-row exceptions).
        let rows: Vec<RECT> = ui.hits.iter().filter_map(|(r, a)| matches!(a, Action::Row(0, _)).then_some(*r)).collect();
        assert!(rows.len() > 4);
        let h = (ROW_H as f32 * scale).round() as i32;
        for r in rows.iter().filter(|r| r.bottom - r.top > (h as f32 * 0.9) as i32) {
            assert!((r.bottom - r.top - h).abs() <= 1, "{scale}: a row of another height");
        }
    }
}

#[test]
fn the_display_cell_finds_its_group_by_name_not_by_place() {
    let (ui, _) = with_state(list_ui(1.0, Page::Play), || actions::click(null_mut(), Action::DisplayCell));
    assert_eq!(ui.page, Page::Settings);
    assert_eq!(ui.groups[ui.group].name, "Display & Output");
    assert_ne!(ui.group, 0);
}

#[test]
fn a_flip_in_basics_shows_at_home_and_the_other_way_and_the_file_has_the_key_once() {
    let (ui, dir) = store_ui(1.0, "sync");
    let (b, home) = (basics_row(&ui, "frame_rate"), home_row(&ui, "frame_rate"));
    assert_eq!(home.0, 1, "Display & Output");
    let (ui, _) = with_state(ui, || with_ui(|ui| actions::apply_choice(ui, b.0, b.1, 3)));
    assert_eq!(ui.groups[0].items[b.1].current(&ui.profiles[0].profile), 3);
    assert_eq!(ui.groups[home.0].items[home.1].current(&ui.profiles[0].profile), 3);
    // The file holds the key once.
    let text = std::fs::read_to_string(&ui.profiles[0].path).unwrap();
    assert_eq!(text.matches("frame_rate").count(), 1, "{text}");
    // A flip at home reads in Basics.
    let (ui, _) = with_state(ui, || with_ui(|ui| actions::apply_choice(ui, home.0, home.1, 2)));
    assert_eq!(ui.groups[0].items[b.1].current(&ui.profiles[0].profile), 2);
    assert_eq!(std::fs::read_to_string(&ui.profiles[0].path).unwrap().matches("frame_rate").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_derived_profile_shows_the_override_badge_and_from_base_in_basics_like_at_home() {
    let (mut ui, dir) = store_ui(1.0, "derived");
    ui.profiles[0].profile.set_setting("upscaler", Some("dlss"));
    ui.save_current();
    let base = ui.profiles[0].clone();
    let own = ui.store.derive(&base, "own").unwrap();
    ui.reload(Some("own"));
    assert!(ui.current().unwrap().base.is_some(), "derived: {}", own.profile.name);
    let (b_up, b_fr, b_res) = (basics_row(&ui, "upscaler"), basics_row(&ui, "frame_rate"), basics_row(&ui, "resolution"));
    // Overrides made in Basics, through the click path.
    let (mut ui, _) = with_state(ui, || {
        with_ui(|ui| {
            actions::apply_choice(ui, b_up.0, b_up.1, 3);
            actions::apply_choice(ui, b_fr.0, b_fr.1, 3);
        })
    });
    shoot(&mut ui, "basics-derived");
    // Rows that differ from the base carry the reset chip; the others say "from base".
    assert!(rect_for(&ui, Action::ResetRow(b_up.0, b_up.1)).is_some());
    assert!(rect_for(&ui, Action::ResetRow(b_fr.0, b_fr.1)).is_some());
    assert!(rect_for(&ui, Action::ResetRow(b_res.0, b_res.1)).is_none());
    // Reset in Basics puts the value back, and the home row sees it.
    let (ui, _) = with_state(ui, || actions::click(null_mut(), Action::ResetRow(b_up.0, b_up.1)));
    let h = home_row(&ui, "upscaler");
    let (p, base) = (&ui.current().unwrap().profile, ui.current().unwrap().base.as_ref().unwrap());
    assert!(!ui.groups[h.0].items[h.1].differs(p, base));
    assert_eq!(ui.groups[h.0].items[h.1].shown(p), "dlss");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_also_in_tag_jumps_to_the_group_of_the_original() {
    for scale in [1.0, 1.5] {
        let mut ui = list_ui(scale, Page::Settings);
        shoot(&mut ui, &format!("basics-tags-{}", (scale * 100.0) as i32));
        let tag = ui.hits.iter().find_map(|(r, a)| matches!(a, Action::Group(n) if *n != 0 && r.left > (300.0 * scale) as i32).then_some(*a)).expect("a tag on the page");
        let Action::Group(home) = tag else { unreachable!() };
        let (ui, _) = with_state(ui, || actions::click(null_mut(), tag));
        assert_eq!(ui.group, home);
        assert_ne!(ui.groups[ui.group].name, "Basics");
    }
}

#[test]
fn the_summary_has_a_frame_generation_cell() {
    let mut ui = list_ui(1.0, Page::Settings);
    // The test card is an RTX 4070: Auto is DLSS.
    assert_eq!(ui.frame_generation_summary(), "Off");
    ui.profiles[0].profile.set_setting("frame_generation", Some("3x"));
    assert_eq!(ui.frame_generation_summary(), "3x \u{b7} DLSS");
    ui.profiles[0].profile.set_setting("frame_generator", Some("mvfg"));
    assert_eq!(ui.frame_generation_summary(), "3x \u{b7} MVFG");
    ui.profiles[0].profile.set_setting("frame_generator", Some("fsr"));
    ui.profiles[0].profile.set_setting("frame_generation", Some("2x"));
    assert_eq!(ui.frame_generation_summary(), "2x \u{b7} FSR");
    ui.profiles[0].profile.settings.remove("frame_generator");
    ui.adapters = vec![vg_gpu::adapters::Adapter { memory_mib: Some(8188), ..vg_gpu::adapters::Adapter::new("NVIDIA GeForce RTX 3060", vg_gpu::adapters::NVIDIA, vg_gpu::adapters::Kind::Hardware) }];
    assert_eq!(ui.frame_generation_summary(), "2x \u{b7} MVFG");
    ui.adapters = vec![vg_gpu::adapters::Adapter::new("Intel(R) Arc(TM) A750", 0x8086, vg_gpu::adapters::Kind::Hardware)];
    assert_eq!(ui.frame_generation_summary(), "2x \u{b7} Auto");
    for scale in SCALES {
        let mut ui = list_ui(scale, Page::Settings);
        ui.profiles[0].profile.set_setting("frame_generation", Some("4x"));
        ui.profiles[0].profile.set_setting("resolution", Some("3840x2160"));
        ui.profiles[0].profile.set_setting("frame_rate", Some("60"));
        ui.profiles[0].profile.set_setting("upscaler", Some("dlss"));
        ui.profiles[0].profile.set_setting("upscaler_mode", Some("ultra performance"));
        shoot(&mut ui, &format!("basics-summary-{}", (scale * 100.0) as i32));
    }
}

#[test]
fn the_memory_row_suggests_and_changes_nothing_until_the_button_is_pressed() {
    for scale in [1.0, 1.5] {
        let (mut ui, dir) = store_ui(scale, "memory");
        ui.ram_mib = Some(32 * 1024 - 80);
        ui.scroll[0] = 100_000;
        let (before, file) = (ui.profiles[0].profile.clone(), std::fs::read_to_string(&ui.profiles[0].path).unwrap());
        // Painting it again and again (the page does) changes and saves nothing.
        for _ in 0..3 {
            shoot(&mut ui, &format!("basics-memory-{}", (scale * 100.0) as i32));
        }
        assert_eq!(ui.profiles[0].profile, before, "drawing changed the profile");
        assert_eq!(std::fs::read_to_string(&ui.profiles[0].path).unwrap(), file, "drawing saved the profile");
        let button = rect_for(&ui, Action::ApplyPreset).expect("the Apply preset button is on the row");
        let (w, h) = ((W as f32 * scale).round() as i32, (H as f32 * scale).round() as i32);
        assert!(button.right <= w && button.bottom <= h - (FOOT as f32 * scale) as i32);
        // The test card has 12010 MiB: the 12 GB preset, set only by the click.
        let (mut ui, _) = with_state(ui, || actions::click(null_mut(), Action::ApplyPreset));
        let p = &ui.profiles[0].profile;
        assert_eq!(p.menu.get("stream_budget").map(String::as_str), Some("3000"));
        assert_eq!(p.menu.get("card_budget").map(String::as_str), Some("10240"));
        assert_eq!(p.menu.len(), 2);
        assert!(p.settings.is_empty() && p.env.is_empty());
        // With the values in, the button is not offered.
        shoot(&mut ui, &format!("basics-memory-applied-{}", (scale * 100.0) as i32));
        assert!(rect_for(&ui, Action::ApplyPreset).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    // A card whose memory is not known: nothing suggested, no button, a click does nothing.
    let (mut ui, dir) = store_ui(1.0, "memory-unknown");
    ui.adapters[0].memory_mib = None;
    ui.scroll[0] = 100_000;
    shoot(&mut ui, "basics-memory-unknown");
    assert!(rect_for(&ui, Action::ApplyPreset).is_none());
    let (ui, _) = with_state(ui, || actions::click(null_mut(), Action::ApplyPreset));
    assert!(ui.profiles[0].profile.menu.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_basics_texts_are_translated_whole() {
    use super::super::i18n::{self, Lang};
    let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let texts = [
        "Basics", "NEW", "Console and window", "Picture", "Frame generation", "World", "Ray tracing", "Memory", "View distance", "Auto (the layer decides)", "Native", "Ultra quality", "Quality", "Balanced", "Ultra performance", "Apply preset",
        "Recommended for this PC: 12 GB card", "Recommended for this PC: not known", "Recommended memory preset", "This profile has these values already.", "also in Display & Output",
        "Quality (x0.67, 1712x960)", "Default: Performance (x0.50, 1280x720)", "Balanced (x0.58)",
        "Streaming 3000 MB \u{b7} card 10240 MB (card 12 GB \u{b7} RAM 32 GB). Suggestion only: press Apply preset to use it.",
        "Frame generator set to MVFG, which is Auto on this card", "Memory preset applied (12 GB card): streaming 3000 MB, card 10240 MB",
    ];
    for lang in [Lang::Fr, Lang::Es, Lang::De, Lang::Ru] {
        i18n::set(lang);
        for text in texts {
            assert_ne!(i18n::tr(text), text, "{lang:?}: not translated: {text}");
        }
        // The numbers come through the pieces.
        assert!(i18n::tr("Quality (x0.67, 1712x960)").contains("1712x960") && i18n::tr("Quality (x0.67, 1712x960)").contains("x0.67"));
        assert!(i18n::tr("Streaming 3000 MB \u{b7} card 10240 MB (card 12 GB \u{b7} RAM 32 GB). Suggestion only: press Apply preset to use it.").contains("10240"));
    }
    i18n::set(Lang::Fr);
    assert_eq!(i18n::tr("Quality (x0.67, 1712x960)"), "Qualit\u{e9} (x0.67, 1712x960)");
    i18n::set(Lang::En);
}
