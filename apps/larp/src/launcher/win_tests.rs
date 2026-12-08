//! The window without showing it: the PLAY page painted into a bitmap at the
//! scales the launcher takes, and the log's mouse and keyboard messages sent
//! to a hidden window. Nothing here reads the driver or elevates.

use super::*;

const SCALES: [f32; 6] = [0.7, 1.0, 1.25, 1.5, 1.75, 2.0];

fn test_ui(scale: f32) -> Ui {
    let dir = std::env::temp_dir().join(format!("vig-window-test-{}", std::process::id()));
    let mut ui = startup::blank_ui(scale, startup::fonts_at(scale), null_mut(), ProfileStore::new(dir), layout::groups());
    ui.gpu = "NVIDIA GeForce RTX 4070".to_owned();
    ui.gpus = vec![ui.gpu.clone()];
    ui.adapters = vec![(ui.gpu.clone(), Some(12282))];
    ui.cache = "Warm \u{b7} 120 files, 1.2 GB".to_owned();
    ui.heap = Heap::Set(2048);
    ui
}

fn fill_log(ui: &mut Ui, lines: usize) {
    ui.show_log = true;
    ui.log_head = "GAME RUNNING".to_owned();
    ui.log.push((1..=lines).map(|n| format!("2026-12-08T10:00:00Z  INFO larp: line number {n} of the test log")));
}

/// Paints the window; with `VIGILANTE_TEST_SHOTS` set, also writes it there as `name`.bmp.
fn shoot(ui: &mut Ui, name: &str) {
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
            let track = ui.log_track;
            // The log reaches to within a line and a margin of the cells below it, and never into them.
            let cells = rect_for(&ui, Action::ProfileCell).unwrap().top;
            assert!(track.bottom < cells, "{scale} {warn}");
            let gap = (cells - track.bottom) as f32 / scale;
            assert!(gap <= 12.0 + 12.0 + 18.0, "{scale} {warn}: {gap} units of empty space under the log");
            assert!(ui.log.rows() >= 20, "{scale} {warn}: {} rows", ui.log.rows());
            assert!(rect_for(&ui, Action::LogBar).is_some());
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
        ui.gpu_pick = pick.to_owned();
        shoot(&mut ui, "unused");
        assert!(rect_for(&ui, Action::HeapFix).is_none(), "{heap:?} {pick}");
    }
}

fn point(x: i32, y: i32) -> LPARAM {
    ((y as u32) << 16 | (x as u32 & 0xFFFF)) as LPARAM
}

#[test]
fn the_wheel_the_scrollbar_and_the_keys_move_the_log() {
    // SAFETY: a window of this thread, never shown, destroyed at the end.
    unsafe {
        let inst = GetModuleHandleW(null());
        let name = wide("LarpLogTest");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(main_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
            hIconSm: null_mut(),
        };
        assert!(RegisterClassExW(&wc) != 0);
        let hwnd = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, W, H, null_mut(), null_mut(), inst, null());
        assert!(!hwnd.is_null());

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
        let track = with_ui(|ui| ui.log_track).unwrap();
        let x = (track.left + track.right) / 2;
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.bottom - 2));
        assert!(with_ui(|ui| ui.log_grab.is_some()).unwrap());
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, point(x - 200, track.top - 50));
        assert_eq!(state(), (0, false));
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, track.top));
        assert!(with_ui(|ui| ui.log_grab.is_none()).unwrap());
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
        UnregisterClassW(name.as_ptr(), inst);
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
    println!("offered: {} MiB", super::heap::recommended(super::heap::card_mib(&adapters, "")));
}
