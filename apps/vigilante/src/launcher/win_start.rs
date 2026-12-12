//! Set-up: the GPU name, the cache summary, dark menus, the window, the
//! first profile, and the message loop.

use super::*;

/// The display adapter's name from the driver's registry class.
fn gpu_name() -> String {
    let b = char::from(92u8);
    let mut best: Option<String> = None;
    for n in 0..10 {
        let key = wide(&format!("SYSTEM{b}CurrentControlSet{b}Control{b}Class{b}{{4d36e968-e325-11ce-bfc1-08002be10318}}{b}{n:04}"));
        let value = wide("DriverDesc");
        let mut hkey = null_mut();
        // SAFETY: zero-ended names and a buffer that live through the calls.
        let name = unsafe {
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, key.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                continue;
            }
            let mut buf = [0u16; 256];
            let mut size = (buf.len() * 2) as u32;
            let mut ty = 0u32;
            let r = RegQueryValueExW(hkey, value.as_ptr(), null(), &mut ty, buf.as_mut_ptr().cast(), &mut size);
            RegCloseKey(hkey);
            if r != 0 {
                continue;
            }
            String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]).trim_end_matches(char::from(0u8)).to_owned()
        };
        if name.is_empty() || name.contains("Basic") || name.contains("Remote") {
            continue;
        }
        if ["NVIDIA", "GeForce", "Radeon", "RTX", "Arc"].iter().any(|k| name.contains(k)) {
            return name;
        }
        best.get_or_insert(name);
    }
    best.unwrap_or_else(|| "GPU unknown".to_owned())
}

/// Every display adapter's name from the driver's registry class (the integrated one too), once
/// each, with its memory in MiB where the driver says it.
pub(super) fn adapter_list() -> Vec<(String, Option<u64>)> {
    let b = char::from(92u8);
    let mut found: Vec<(String, Option<u64>)> = Vec::new();
    for n in 0..10 {
        let key = wide(&format!("SYSTEM{b}CurrentControlSet{b}Control{b}Class{b}{{4d36e968-e325-11ce-bfc1-08002be10318}}{b}{n:04}"));
        let value = wide("DriverDesc");
        let memory = wide("HardwareInformation.qwMemorySize");
        let mut hkey = null_mut();
        // SAFETY: zero-ended names and buffers that live through the calls.
        let (name, mib) = unsafe {
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, key.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                continue;
            }
            let mut buf = [0u16; 256];
            let mut size = (buf.len() * 2) as u32;
            let mut ty = 0u32;
            let r = RegQueryValueExW(hkey, value.as_ptr(), null(), &mut ty, buf.as_mut_ptr().cast(), &mut size);
            let mut bytes = 0u64;
            let mut len = 8u32;
            let m = RegQueryValueExW(hkey, memory.as_ptr(), null(), &mut ty, (&raw mut bytes).cast(), &mut len);
            RegCloseKey(hkey);
            if r != 0 {
                continue;
            }
            let name = String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]).trim_end_matches(char::from(0u8)).to_owned();
            (name, (m == 0 && len == 8 && bytes > 0).then_some(bytes >> 20))
        };
        if name.is_empty() || name.contains("Basic") || name.contains("Remote") {
            continue;
        }
        match found.iter_mut().find(|(f, _)| *f == name) {
            Some((_, have)) => *have = (*have).max(mib),
            None => found.push((name, mib)),
        }
    }
    found
}

/// DXGI's adapters; where it gives none, the driver registry's, with nothing said about them.
pub(super) fn adapters() -> Vec<vg_gpu::adapters::Adapter> {
    use vg_gpu::adapters::{Adapter, Kind, NVIDIA};
    let found = vg_gpu::adapters::list();
    if !found.is_empty() {
        return found;
    }
    adapter_list()
        .into_iter()
        .enumerate()
        .map(|(n, (name, memory_mib))| {
            let vendor = if heap::looks_nvidia(&name) { NVIDIA } else { 0 };
            Adapter { memory_mib, preference: n, ..Adapter::new(&name, vendor, Kind::Unknown("read from the registry")) }
        })
        .collect()
}

/// What the cache folder holds, looked at to a small depth and count.
fn cache_status() -> String {
    let Ok(cfg) = vg_core::Config::load() else { return "Unknown \u{b7} no cache folder".to_owned() };
    let (mut files, mut bytes) = (0u64, 0u64);
    for e in walkdir::WalkDir::new(&cfg.cache_dir).max_depth(4).into_iter().flatten().take(50_000) {
        if let Ok(m) = e.metadata()
            && m.is_file()
        {
            files += 1;
            bytes += m.len();
        }
    }
    if files == 0 {
        "Cold cache \u{b7} shaders compile on first launch".to_owned()
    } else {
        format!("Warm \u{b7} {files} files, {:.1} GB", bytes as f64 / 1e9)
    }
}

fn dark_menus() {
    // SAFETY: uxtheme's ordinals 135 (SetPreferredAppMode) and 136 (FlushMenuThemes), as Windows
    // 10 1903 and later have them; a missing one is skipped.
    unsafe {
        let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(lib, 135usize as *const u8) {
            let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(1);
        }
        if let Some(f) = GetProcAddress(lib, 136usize as *const u8) {
            let f: extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

fn class(name: &str, proc_: WNDPROC, brush: HBRUSH, inst: *mut std::ffi::c_void) -> Result<()> {
    let n = wide(name);
    // SAFETY: the name lives through the call.
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: proc_,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            // Icon resource 1 (`build.rs`): the window's icon in the taskbar and Alt+Tab.
            hIcon: LoadIconW(inst, 1usize as *const u16),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            lpszMenuName: null(),
            lpszClassName: n.as_ptr(),
            hIconSm: LoadIconW(inst, 1usize as *const u16),
        };
        if RegisterClassExW(&wc) == 0 {
            bail!("window class {name} not registered");
        }
    }
    Ok(())
}

fn first_profile(ui: &mut Ui) {
    // First start: a profile of what the files hold today.
    let from = (!ui.title.is_empty()).then(|| super::super::live_files(std::path::Path::new(&ui.title)).ok()).flatten();
    let p = from.map_or_else(|| Profile::new("Default"), |l| super::super::capture("Default", &l));
    if let Err(e) = ui.store.create(p) {
        ui.say(&format!("No profile made: {e}"), false);
    }
    ui.profiles = ui.store.list();
}

/// The state before anything of this PC is read into it.
pub(super) fn blank_ui(scale: f32, fonts: Fonts, brush_bg: HBRUSH, store: ProfileStore, groups: Vec<Group>) -> Ui {
    Ui {
        scale,
        fonts,
        brush_bg,
        page: Page::Play,
        group: 0,
        msel: 0,
        scroll: vec![0; groups.len()],
        pscroll: 0,
        sess: Vec::new(),
        sess_sel: None,
        sess_scroll: 0,
        sess_loading: false,
        sess_fresh: false,
        sess_rec: None,
        focus: None,
        hover: None,
        hits: Vec::new(),
        groups,
        store,
        profiles: Vec::new(),
        sel: None,
        title: String::new(),
        gpu: String::new(),
        gpus: Vec::new(),
        gpu_pick: String::new(),
        cache: String::new(),
        note: None,
        banner: None,
        tracking: false,
        heap: Heap::Unknown,
        heap_choice: 0,
        heap_waiting: None,
        heap_note: None,
        runtime: Vec::new(),
        runtime_note: None,
        mfg: super::super::mfg::Status::NotInstalled,
        vise: super::super::vise_install::Status::NotInstalled,
        adapters: Vec::new(),
        orig: None,
        skip: false,
        paths: super::super::setup::Paths { home: Default::default(), cache: Default::default(), data: Default::default(), chosen: [false; 3] },
        installing: None,
        launch_after: false,
        only_over: false,
        escroll: 0,
        sscroll: 0,
        search: Default::default(),
        eonly: false,
        efocus: false,
        egroup: String::new(),
        keep: false,
        lib: Vec::new(),
        save_sel: None,
        game: None,
        log: LogView::default(),
        log_out: Follower::default(),
        log_err: Follower::default(),
        bar: None,
        bar_grab: None,
        log_head: String::new(),
        show_log: false,
    }
}

pub(super) fn fonts_at(scale: f32) -> Fonts {
    Fonts {
        title: make_font(theme::TITLE_FACE, 30, 400, scale),
        brand: make_font(theme::TITLE_FACE, 34, 400, scale),
        tab: make_font(theme::TITLE_FACE, 22, 400, scale),
        body: make_font(theme::BODY_FACE, 15, 400, scale),
        bold: make_font(theme::BODY_FACE, 16, 600, scale),
        small: make_font(theme::BODY_FACE, 13, 400, scale),
        big: make_font(theme::TITLE_FACE, 150, 400, scale),
    }
}

pub(super) fn run(start: Option<super::super::Start>) -> Result<()> {
    // SAFETY: Win32 calls on this thread, every pointer to a value that lives through its call.
    unsafe {
        FreeConsole();
        SetProcessDPIAware();
        dark_menus();
        // The window is 20% larger (W x H), its contents keep their size; it always fits the screen.
        let (sx, sy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let fit = (sx as f32 * 0.96 / W as f32).min(sy as f32 * 0.92 / H as f32);
        let scale = (GetDpiForSystem() as f32 / 96.0).min(fit);
        let inst = GetModuleHandleW(null());
        let brush_bg = CreateSolidBrush(rgb(theme::BACKGROUND));
        class("VigilanteLauncher", Some(main_proc), null_mut(), inst)?;
        class("VigilantePrompt", Some(prompt_proc), brush_bg, inst)?;
        class("VigilantePopup", Some(popup_proc), null_mut(), inst)?;
        class("VigilantePrewarm", Some(prewarm_proc), null_mut(), inst)?;
        class("VigilanteUpdateBox", Some(updatebox_proc), null_mut(), inst)?;
        class("VigilanteMsg", Some(msgbox_proc), null_mut(), inst)?;
        class("VigilanteFiles", Some(files_proc), null_mut(), inst)?;

        let (pw, ph) = ((W as f32 * scale).round() as i32, (H as f32 * scale).round() as i32);
        let (cn, title) = (wide("VigilanteLauncher"), wide("VIgilante"));
        let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU;
        let main = CreateWindowExW(WS_EX_APPWINDOW, cn.as_ptr(), title.as_ptr(), style, ((sx - pw) / 2).max(0), ((sy - ph) / 2).max(0), pw, ph, null_mut(), null_mut(), inst, null());
        if main.is_null() {
            bail!("window not created");
        }
        let fonts = fonts_at(scale);
        let store = ProfileStore::new(super::super::profile_dir());
        store.migrate_env_names();
        store.install_shipped(env!("CARGO_PKG_VERSION"));
        let last = Last::load(&store.dir);
        let groups = layout::groups();
        let mut ui = blank_ui(scale, fonts, brush_bg, store, groups);
        ui.adapters = adapters();
        ui.gpu = gpu_name();
        ui.gpus = vg_gpu::adapters::keys(&ui.adapters);
        ui.gpu_pick = super::super::gpu_choice();
        let card = ui.card().map(|c| c.name.clone()).unwrap_or_default();
        super::super::setup::set_card(&super::super::setup::game_card(&card, &ui.gpus, &ui.gpu));
        ui.cache = cache_status();
        ui.skip = super::super::skipped();
        ui.paths = super::super::paths();
        ui.keep = super::super::keep_open();
        ui.lib = super::super::saves::library(&ui.paths.home.join("saves-library"));
        // Any NVIDIA adapter, not only the first listed (a processor's own graphics may come before it).
        if !ui.adapters.iter().any(|a| a.vendor == vg_gpu::adapters::NVIDIA) {
            ui.heap = Heap::NotNvidia;
        }
        ui.runtime = super::wruntime::read_now();
        ui.mfg = super::super::mfg::status_now(&super::super::bin_dir());
        ui.vise = super::super::vise_install::status_now();
        let read_heap = ui.heap == Heap::Unknown;
        let from_game = super::super::game_dir().and_then(|d| super::super::title_in(&d)).map(|p| p.to_string_lossy().into_owned());
        ui.title = [Some(last.title.clone()), from_game].into_iter().flatten().find(|t| !t.is_empty() && std::path::Path::new(t).is_file()).unwrap_or_default();
        if let Some(s) = &start {
            ui.title = s.title.to_string_lossy().into_owned();
            let kept: Vec<&str> = s.args.iter().map(String::as_str).take_while(|a| *a != "--").filter(|a| *a != "--execute").collect();
            if !kept.is_empty() {
                ui.say(&format!("Options from the command line are kept: {}", kept.join(" ")), true);
            }
            ui.orig = Some(s.args.clone());
        }
        ui.profiles = ui.store.list();
        if ui.profiles.iter().all(|s| super::super::profile::is_shipped(&s.path)) {
            first_profile(&mut ui);
        }
        ui.sel = ui.profiles.iter().position(|s| s.profile.name == last.profile).or((!ui.profiles.is_empty()).then_some(0));
        ui.heap_choice = heap::choice_of(recommended_for(&ui));
        // Logs of the old `larp-` naming lying in the home or beside the program move into `logs` as
        // `vigilante-*` (a move: nothing is copied, deleted or overwritten).
        {
            let logs = ui.paths.logs();
            let mut from = vec![ui.paths.home.clone()];
            if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf)).filter(|d| *d != ui.paths.home) {
                from.push(exe_dir);
            }
            let (mut moved, mut left) = (0, 0);
            for dir in &from {
                let done = vg_core::logging::migrate_old_logs(dir, &logs);
                (moved, left) = (moved + done.moved, left + done.left);
            }
            if moved > 0 || left > 0 {
                let kept = if left > 0 { format!(", {left} left where they are (new name taken or file in use)") } else { String::new() };
                ui.say(&format!("Old larp-* logs: {moved} moved into the logs folder as vigilante-*{kept}"), left == 0);
            }
        }
        UI.with(|u| *u.borrow_mut() = Some(ui));

        if read_heap {
            start_read(main);
        }
        ShowWindow(main, SW_SHOW);
        // Look for a new version at every start (quietly: only a newer one is said).
        super::wsetup::check_update_at_start(main);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
