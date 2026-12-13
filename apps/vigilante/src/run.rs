use std::path::Path;

use anyhow::{Context, Result};

use crate::{Console, Unimplemented};

pub fn run(
    exe: &Path,
    unimplemented: Unimplemented,
    strict: bool,
    execute: bool,
    console: Option<Console>,
    stream_budget: Option<u64>,
    card_budget: Option<u64>,
    title_args: &[String],
) -> Result<()> {
    use std::sync::Arc;
    use vg_hle::{HleResolver, HostPolicy};
    use vg_loader::{BindReport, UnimplementedPolicy, WithTitleDlls};

    // A title that relaunched itself: the old process must be gone first.
    vg_hle::modules::lifecycle::wait_for_previous();
    // This run's log, with the card's time by what ran, in a file beside the binary
    // (`VIGILANTE_PROFILE_LOG=0`: none). Before the title's threads exist: it sets a switch.
    if execute && let Some(path) = vg_core::logging::start_profile_file() {
        println!("profile log    {}", path.display());
    }
    // Which allocator the process runs on (`VIGILANTE_MIMALLOC`, in a build with the `mimalloc` feature).
    if execute {
        tracing::info!("allocator: {}", crate::allocator::name());
    }
    // `VIGILANTE_HEADLESS=1` (off by default): cores, priority and the per-second line, before the title's threads.
    if execute {
        vg_gpu::headless::start();
        vg_gpu::mute::start();
        vg_gpu::server::start();
    }
    let cfg = vg_core::Config::load()?;
    let original = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let prepared = vg_loader::prepare(&original)?;
    let hash = prepared.original_hash.to_hex();
    let build = vg_game::identify(&hash);
    match build {
        Some(build) => println!("build          {} ({hash})", build.label),
        None => println!("build          unknown ({hash})"),
    }

    let images = cfg.cache_subdir("images")?;
    if execute
        && let Err(e) = crate::shaders_cmd::auto_import_bundled_hints(&cfg, exe.parent())
    {
        tracing::warn!(error = %e, "bundled shader hints auto-import failed");
        eprintln!("hints          auto-import skipped: {e}");
    }
    vg_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
    // Our replacement shaders, before the title starts.
    vg_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    // DirectStorage's decoded results, beside the translations.
    vg_hle::modules::dstorage::use_cache(cfg.cache_subdir("dstorage")?);
    let image = vg_loader::load(&prepared, &images)?;
    // The title's watchdog is fed while a draw or dispatch waits for its
    // pipeline (`vg_gpu::pipeline`, "wait for every pipeline").
    if let Some(heartbeat) = vg_loader::watchdog_heartbeat(image.base(), &prepared.original_hash) {
        vg_hle::modules::d3d12x::feed_watchdog_at(heartbeat);
    }
    quiet_title_watchdog(image.base(), &prepared.original_hash);
    // The program is mapped from the copy `load` wrote: the file's bytes
    // and their patched copy are not read again, and were held for the
    // whole run (two blocks of 114.7 MB each for the title, in
    // physical memory: one run's memory map).
    drop(prepared);
    vg_hle::runtime::set_main_image(image.base());
    vg_hle::runtime::set_image_path(image.base(), exe);
    vg_hle::modules::kernel::set_title_args(exe, title_args);
    println!(
        "mapped at      {:#x} (preferred {:#x})",
        image.base(),
        image.info().image_base
    );
    let resolver = HleResolver::new(if strict {
        HostPolicy::none()
    } else {
        HostPolicy::default()
    });
    let wanted = |dll: &str| title_dll(&resolver.host, dll);
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    // A missing manifest leaves id 0 and no storage quota.
    let manifest =
        std::fs::read_to_string(title_dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = vg_hle::runtime::Title::from_manifest(&manifest);
    let storage = cfg.data_subdir(&format!("{:08X}/storage", title.id))?;
    println!(
        "title          {:08X}, storage {} ({} MB)",
        title.id,
        storage.display(),
        title.storage_bytes >> 20
    );
    // The console's fixed drives: the package as `G:`, temporary files `T:`.
    vg_hle::modules::files::mount_at('G', title_dir);
    let temp = cfg.data_subdir(&format!("{:08X}/temp", title.id))?;
    vg_hle::modules::files::mount_at('T', &temp);
    vg_hle::runtime::set_title(vg_hle::runtime::Title { storage, ..title });
    // The command line's console, else the one chosen in the settings menu
    // (kept beside the settings file), else Series X.
    let chosen = vg_hle::settings::chosen_console(&vg_hle::runtime::title().settings_file());
    vg_hle::settings::console_from_command_line(console.is_some());
    let console = console.unwrap_or(if chosen == Some(true) { Console::SeriesS } else { Console::SeriesX });
    vg_hle::console::set(match console {
        Console::SeriesX => vg_hle::console::Console::SeriesX,
        Console::SeriesS => vg_hle::console::Console::SeriesS,
    });
    println!("console        {}", vg_hle::console::current().name());
    vg_hle::cardmem::ask(card_budget.map(|mb| mb << 20));
    let dlls = vg_loader::load_title_dlls(image.info(), title_dir, &images, &wanted)?;
    for (name, dll) in &dlls {
        println!("title dll      {name} at {:#x}", dll.base());
        vg_hle::runtime::set_image_path(dll.base(), &title_dir.join(name));
    }

    let policy = match unimplemented {
        Unimplemented::Trap => UnimplementedPolicy::Trap,
        Unimplemented::Zero => UnimplementedPolicy::ReturnZero,
    };
    let with_dlls = WithTitleDlls {
        inner: &resolver,
        dlls: &dlls,
    };
    // The title's Bink exports go through the movie skipper when
    // VIGILANTE_SKIP_BINK / VIGILANTE_SKIP_INTRO ask for it (bound as before otherwise).
    let with_dlls = vg_hle::modules::bink::SkipMovies { inner: &with_dlls };
    let show = |name: &str, report: BindReport| {
        println!(
            "bound          {name}: {} hle, {} host, {} title, {} missing",
            report.hle,
            report.host,
            report.title,
            report.missing.len()
        );
        for m in &report.missing {
            println!("  missing      {}!{}", m.dll, m.symbol);
        }
    };
    for (name, dll) in &dlls {
        show(name, dll.bind_imports(&with_dlls, policy)?);
    }
    let exe_name = exe.file_name().unwrap_or_default().to_string_lossy();
    show(&exe_name, image.bind_imports(&with_dlls, policy)?);
    if !execute {
        println!("not executing (pass --execute to start the title)");
        return Ok(());
    }
    // Native PlayStation button prompts (Cross / Circle / Square / Triangle / L1-R2 / Touchpad)
    // and PC Keyboard key-cap prompts:
    //   VIGILANTE_PROMPTS=auto (default), chosen once at start:
    //     VIGILANTE_CONTROLS=mnk                      -> keyboard key caps
    //     a DualSense/DS4 pad is connected       -> PlayStation prompts
    //     VIGILANTE_CONTROLS=pad, or an XInput pad    -> stock Xbox prompts
    //     no controller at all                   -> keyboard key caps
    //   VIGILANTE_PROMPTS=playstation|ps|dualsense: force PlayStation prompts
    //   VIGILANTE_PROMPTS=keys|keycaps|keyboard|kb: force PC keyboard key-cap prompts
    //   VIGILANTE_PROMPTS=xbox: keep stock Xbox prompts
    {
        let prompts_env = std::env::var("VIGILANTE_PROMPTS").ok();
        let env_lc = prompts_env.as_deref().map(|s| s.trim().to_ascii_lowercase());
        let style = match env_lc.as_deref() {
            Some("xbox") => None,
            Some("playstation" | "ps" | "dualsense") => Some(vg_game::prompts::Style::PlayStation),
            Some("keys" | "keycaps" | "keyboard" | "kb") => Some(vg_game::prompts::Style::KeyCaps),
            _ => auto_prompt_style(),
        };
        // TrueKeys' key caps take the place of the layer's prompts; with its caps off, the
        // layer's key caps stay out (they show the layer's keys, not TrueKeys').
        let truekeys = vg_hle::modules::gameinput::truekeys_mod::wanted(&hash);
        let truekeys_caps = truekeys && vg_hle::modules::gameinput::truekeys_mod::keycaps();
        let style = style.filter(|&s| !truekeys_caps && !(truekeys && s == vg_game::prompts::Style::KeyCaps));
        if let Some(style) = style {
            let label = match style {
                vg_game::prompts::Style::PlayStation => "PlayStation symbols",
                vg_game::prompts::Style::KeyCaps => "Keyboard key caps",
            };
            
            if style == vg_game::prompts::Style::KeyCaps
                && vg_hle::modules::gameinput::mouse::mnk_enabled()
            {
                vg_game::prompts::use_bound_keys(
                    vg_hle::modules::gameinput::prompt_keys(),
                );
            }
            
            if let Some(b) = build {
                match unsafe { vg_game::prompts::hook::install(&image, b.key_prompts, style) } {
                    Ok(()) => println!("prompts        {label}: hook placed"),
                    Err(refused) => println!("prompts        {label}: {refused}"),
                }
            }
        }
        vg_hle::modules::gameinput::install_dualsense_triggers();
    }
    // AMD only: address space below 4 GiB held back before the host device is made.
    vg_hle::modules::xmem::reserve_low4g_cushion();
    // Which processors title threads run on, before anything starts one.
    vg_hle::modules::placement::start();
    // The settings file before the hooks that read it.
    vg_hle::settings::load(vg_hle::runtime::title().settings_file());
    if let Some(res) = vg_hle::settings::requested_resolution() {
        let series_s = matches!(console, Console::SeriesS);
        if vg_game::settings::is_native_ultrawide(res) {
            let legacy = if vg_hle::modules::d3d12x::virtual_hud() {
                anyhow::ensure!(!series_s, "experimental virtual HUD requires Series X");
                let size = vg_hle::modules::d3d12x::selected_virtual_size(res)
                    .context("HUD dimensions exceed supported texture limits")?;
                crate::hud_virtual::install(image.base(), &hash, &original, res)?;
                size
            } else {
                (3840, 2160)
            };
            // SAFETY: the mapped image is live and no title thread has started.
            unsafe { crate::hooks::ultrawide_output(&hash, image.base(), series_s, res, legacy)? };
            let _ = vg_core::NATIVE_OUTPUT.set(res);
            println!("resolution     native SDR display mode {}x{}", res.0, res.1);
            if !series_s && vg_game::settings::wide_scene_may_not_fit(res, vg_hle::settings::requested_render_part()) {
                let advice = "this output at this render size is more than the title's render-target memory is made for: it is expected to stop at start, use DLSS or FSR at quality or lower";
                tracing::warn!(width = res.0, height = res.1, "ultrawide: {advice}");
                println!("resolution     {advice}");
            }
        } else {
            crate::hooks::ui_pool_for_resolution(&hash, image.base(), series_s, res);
        }
    }
    drop(original);
    vg_loader::report_crashes();
    vg_loader::log_crashes_to(temp.with_file_name("crashes.log"));
    vg_hle::modules::kernel::report_host_aborts();
    vg_hle::runtime::use_console_timers();
    // Every thread's stack when the title stops for good (the stall observer).
    vg_hle::modules::d3d12x::stacks_at_stall(vg_loader::dump_stacks);
    #[cfg(feature = "diagnostics")]
    diagnostics();
    // Before any hook: it aims the title's instructions at moved arrays, and a detour's copy of some would not follow.
    crate::subrender::recording_threads(&hash, image.base());
    bvh_builder(&image, &hash)?;
    crate::hooks::constant_uploads(&hash, image.base());
    crate::hooks::audio_mix_unlock(&hash, image.base());
    crate::hooks::capacities(&hash, image.base());
    crate::pieces::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    crate::hooks::stream_pager(&hash, image.base(), stream_budget.map(|mb| mb << 20)).map_err(anyhow::Error::msg)?;
    crate::mips::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    crate::hooks::streamed_final(&hash, image.base());
    crate::hooks::render_phases(&hash, image.base());
    crate::hooks::render_phases_create(&hash, image.base());
    crate::hooks::reflex(&hash, image.base());
    crate::hooks::global_tables(&hash, image.base());
    crate::hooks::descriptor_tables(&hash, image.base());
    crate::hooks::wcheap_final(&hash, image.base());
    dlss(&hash, &image)?;
    if vg_hle::modules::d3d12x::virtual_hud()
        && let Some(mode) = vg_game::hooks::hooks(&hash).and_then(|hooks| hooks.upscaler_mode)
        && let Some(&output) = vg_core::NATIVE_OUTPUT.get()
        && crate::hooks::frame_reset_for_hud(image.base(), &mode)
    {
        crate::hud_virtual::configure_live(image.base(), image.base() + mode.reset_request, output);
    }
    crate::hooks::view_pool_free(&hash, image.base());
    crate::hooks::stream_band_choice(&hash, image.base());
    crate::hooks::settings(&hash, image.base());
    crate::hooks::first_person(&hash, image.base());
    crate::hooks::population(&hash, image.base());
    crate::hooks::rain_height_range(&hash, image.base());
    // The opt-in ultrawide patches (safe zone range and the others of `uwports`): none unless asked for.
    crate::uwports::install(&hash, image.base());
    // The TrueKeys mod (`VIGILANTE_TRUEKEYS=1`). With it in, the layer's own mouse hooks stay out.
    // SAFETY: the mapped title image; no title thread runs yet.
    unsafe { vg_hle::modules::gameinput::truekeys_mod::install(&hash, image.base()) };
    let truekeys = vg_hle::modules::gameinput::truekeys_mod::installed();
    // The Kerosene mod (`VIGILANTE_KEROSENE=1`): its files go in a folder beside the program.
    if vg_kerosene::wanted() {
        match std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("kerosene"))) {
            // SAFETY: the mapped title image; no title thread runs yet.
            Some(dir) => {
                unsafe { vg_kerosene::install(image.base(), &dir) };
            }
            None => tracing::warn!("Kerosene is off: no folder beside the program for its files"),
        }
    }
    // The Server/Online mod (`VIGILANTE_ONLINE=server|client`): on the same script tick, with its own script.
    if vg_online::wanted() {
        // SAFETY: the mapped title image; no title thread runs yet.
        unsafe { vg_online::install(image.base()) };
    }
    // The mouse on the world map (build 1.0.2.1 only), before the title runs.
    // SAFETY: the mapped title image; no title thread runs yet.
    if truekeys {
        // TrueKeys has the map mouse and the camera.
    } else if vg_hle::modules::gameinput::kbm_experimental() {
        vg_hle::mouselook::install_for(&hash, image.base());
    } else {
        unsafe { vg_hle::mapmouse::install(image.base()) };
    }
    crate::copyback::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    #[cfg(feature = "diagnostics")]
    crate::hooks::mip_counts(&hash, image.base());
    #[cfg(feature = "diagnostics")]
    crate::hooks::speech(&hash, image.base());
    crate::hooks::video_planes(&hash, image.base());
    crate::heap_events::heap_events(&hash, image.base());
    // Direct 1:1 mouse camera (`VIGILANTE_MOUSE_CAMERA=direct`), before the title runs.
    // SAFETY: the mapped title image; no title thread runs yet.
    if !truekeys && !vg_hle::modules::gameinput::kbm_experimental() {
        unsafe { vg_hle::mousehook::install(image.base()) };
    }
    // Keyboard driving and the vehicle camera auto-center switch (both opt-in).
    // SAFETY: the mapped title image; no title thread runs yet.
    unsafe { vg_hle::vehicle::install(&hash, image.base()) };
    let late = LateDlls {
        host: resolver.host.clone(),
        title_dir: title_dir.to_owned(),
        cache_dir: images,
        policy,
        mapped: std::sync::Mutex::new(dlls.clone()),
        lock: LoaderLock::default(),
    };
    vg_hle::runtime::set_title_dll_loader(Box::new(move |file| {
        late.load(file, show).map_err(|e| format!("{e:#}"))
    }));
    // SAFETY: imports are bound; from here on we run title code.
    let main = unsafe { Arc::new(image).spawn_main(dlls, vg_hle::modules::placement::title_thread)? };
    let code = main
        .join()
        .map_err(|_| anyhow::anyhow!("title main thread panicked"))??;
    println!("title exited with {code}");
    Ok(())
}

/// The title's calls into the console's ray-tracing structure builder
/// (`XboxBvhBuilder.dll`) go to `vg_gpu::bvh`, which answers the prebuild with the host's
/// sizes and the build, rehydrate and copy calls with host structures alone (the prebuild with
/// the DLL's own when the host has no ray tracing), and the title's structure memory is the
/// layer's buffers (`crate::hooks::bvh_memory`). Only if all four imports are there and both
/// memory functions are detoured; else no import is touched (a detour placed runs the function
/// as it was), and nothing builds the title's structures.
fn bvh_builder(image: &vg_loader::LoadedImage, hash: &str) -> Result<()> {
    use vg_hle::bvh;
    const DLL: &str = "xboxbvhbuilder";
    const PREBUILD: &str = "?GetRaytracingAccelerationStructurePrebuildInfo@XboxBvhBuilder@@";
    let imports = [
        (PREBUILD, bvh::prebuild as *const () as usize),
        ("?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::build as *const () as usize),
        ("?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::rehydrate as *const () as usize),
        ("?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@", bvh::copy as *const () as usize),
    ];
    // All four first: one missing, or bound to nothing (the prebuild's is called without host
    // ray tracing), leaves every slot as it was.
    let bound = |symbol: &str| image.bound_import(DLL, symbol).is_some_and(|(_, at)| at != 0);
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| !bound(symbol)) {
        tracing::warn!("hook: none for the ray-tracing structure builder: no bound import {missing}");
        return Ok(());
    }
    if !crate::hooks::bvh_memory(hash, image.base()) {
        tracing::warn!("hook: none for the ray-tracing structure builder: its structure memory's functions are not detoured");
        return Ok(());
    }
    let mut console_prebuild = 0;
    for (symbol, entry) in imports {
        let original = image.hook_import(DLL, symbol, entry)?;
        if symbol == PREBUILD {
            console_prebuild = original.unwrap_or(0);
        }
        tracing::debug!("hook: {symbol} (host ray tracing)");
    }
    bvh::now_hooked(console_prebuild);
    Ok(())
}

/// Unless `VIGILANTE_UPSCALER=off`: the title's FidelityFX upscaler is answered
/// by DLSS, FSR or DittoSR (`vg_gpu::dlss`, `vg_gpu::fsr`): the four
/// FidelityFX imports go to the layer and the title's upscaler pick is
/// detoured to the FidelityFX path. Everything is checked first (the build's
/// hooks, the imports, NGX, AMD's runtime and DittoSR's on the host device);
/// each one missing is said, and with none the title is left as it is.
fn dlss(hash: &str, image: &vg_loader::LoadedImage) -> Result<()> {
    use vg_hle::dlss;
    if !dlss::wanted() {
        return Ok(());
    }
    let not_used = |why: &str| {
        println!("dlss           not used: {why}");
        dlss::not_used(why);
    };
    const DLL: &str = "amd_fidelityfx_loader_xbox";
    let Some(mode) = vg_game::hooks::hooks(hash).and_then(|h| h.upscaler_mode) else {
        not_used("no hooks for this build (the upscaler's pick)");
        return Ok(());
    };
    let imports = [
        ("ffxCreateContext", dlss::create_context as *const () as usize),
        ("ffxDestroyContext", dlss::destroy_context as *const () as usize),
        ("ffxDispatch", dlss::dispatch as *const () as usize),
        ("ffxQuery", dlss::query as *const () as usize),
    ];
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| image.bound_import(DLL, symbol).is_none()) {
        not_used(&format!("no import {missing}"));
        return Ok(());
    }
    // Each upscaler readied by itself: one missing leaves the other.
    let mut ready = false;
    let (amd, ditto) = (vg_hle::ffx::Library::Amd, vg_hle::ffx::Library::Ditto);
    for (upscaler, name, prepared) in [
        (dlss::DLSS, "DLSS", dlss::prepare()),
        (dlss::FSR, "FSR", vg_hle::fsr::prepare(amd)),
        (dlss::DITTO, "DittoSR", vg_hle::fsr::prepare(ditto)),
    ] {
        match prepared {
            Ok(line) => {
                println!("dlss           {name}: {line}");
                ready = true;
            }
            Err(why) => {
                println!("dlss           {name} not there: {why}");
                dlss::missing(upscaler, &why);
            }
        }
    }
    if !ready {
        not_used("neither DLSS, FSR nor DittoSR is there");
        return Ok(());
    }
    // The imports first: only the FidelityFX path calls them, and it is not
    // taken until the pick is detoured. The console's FidelityFX code is
    // never called.
    for (symbol, entry) in imports {
        image.hook_import(DLL, symbol, entry)?;
        tracing::debug!("hook: {symbol} (VIGILANTE_UPSCALER)");
    }
    if crate::hooks::upscaler_mode(image.base(), &mode) {
        // Frame generation goes by the upscaler dispatch's inputs.
        crate::hooks::camera_source(hash, image.base());
        // Each generator's answer: NGX's where DLSS's prepare made it
        // ready, AMD's where its runtime loads (`vg_hle::ffx::prepare`).
        for line in vg_hle::dlssfg::prepare() {
            println!("dlss           {line}");
        }
    }
    Ok(())
}

/// The debugging aids (README): scheduled stack dumps.
#[cfg(feature = "diagnostics")]
fn diagnostics() {
    vg_loader::dump_stacks_on_schedule();
    vg_hle::modules::audio::timing_probe();
}

/// DLLs the host or our runtime provide are never taken from the title.
fn title_dll(host: &vg_hle::HostPolicy, dll: &str) -> bool {
    !host.allows(dll) && !vg_hle::registry().iter().any(|m| m.serves(dll))
}

/// Title DLLs the title loads itself (`LoadLibrary`) that nothing imports,
/// e.g. The title's upscaler behind its FidelityFX loader.
struct LateDlls {
    host: vg_hle::HostPolicy,
    title_dir: std::path::PathBuf,
    cache_dir: std::path::PathBuf,
    policy: vg_loader::UnimplementedPolicy,
    /// Every title DLL mapped so far, to bind new ones against.
    mapped: std::sync::Mutex<Vec<(String, vg_loader::LoadedImage)>>,
    lock: LoaderLock,
}

impl LateDlls {
    /// Every `LoadLibrary` of the title comes here first. Returns a title
    /// image called `file`, mapping it and the title DLLs it needs first,
    /// binding them and running their `DllMain` on the calling thread, as
    /// the Windows loader would; `None` if `file` is no title image.
    fn load(
        &self,
        file: &str,
        show: impl Fn(&str, vg_loader::BindReport),
    ) -> Result<Option<usize>> {
        use vg_hle::runtime::{forget_image, image_named, set_image_path};
        // Waits while another thread initialises a DLL; a `DllMain` that
        // loads another DLL re-enters.
        self.lock.hold(|| {
            if let Some(base) = image_named(file) {
                return Ok(Some(base));
            }
            let new = {
                let mut mapped = self.mapped.lock().unwrap_or_else(|e| e.into_inner());
                let wanted = |dll: &str| title_dll(&self.host, dll) && image_named(dll).is_none();
                let new = vg_loader::load_title_dll(
                    file,
                    &self.title_dir,
                    &self.cache_dir,
                    &wanted,
                )?;
                let hle = vg_hle::HleResolver::new(self.host.clone());
                let old = vg_loader::WithTitleDlls {
                    inner: &hle,
                    dlls: &mapped,
                };
                let resolver = vg_loader::WithTitleDlls {
                    inner: &old,
                    dlls: &new,
                };
                // As at startup: Bink imports of DLLs loaded later too.
                let resolver = vg_hle::modules::bink::SkipMovies { inner: &resolver };
                for (name, dll) in &new {
                    println!(
                        "title dll      {name} at {:#x} (loaded by the title)",
                        dll.base()
                    );
                    show(name, dll.bind_imports(&resolver, self.policy)?);
                    set_image_path(dll.base(), &self.title_dir.join(name));
                }
                // Visible before their `DllMain`s run, which may load more.
                mapped.extend(new.iter().cloned());
                new
            };
            let failed = new.iter().enumerate().find_map(|(i, (name, dll))| {
                // SAFETY: bound above, dependencies attached first.
                let attached = unsafe { dll.attach() };
                attached
                    .err()
                    .map(|e| (i, e.context(format!("attaching {name}"))))
            });
            let Some((i, error)) = failed else {
                return Ok(new.last().map(|(_, dll)| dll.base()));
            };
            // As `LoadLibrary` does when a `DllMain` fails: detach what this
            // load attached (the failed one too) and unmap all of it.
            let bases: Vec<_> = new.iter().map(|(_, d)| d.base()).collect();
            self.mapped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(_, d)| !bases.contains(&d.base()));
            for (_, done) in new[..=i].iter().rev() {
                // SAFETY: attached (or failing to) on this thread just now.
                unsafe { done.detach() };
            }
            for (_, dll) in new {
                forget_image(dll.base());
                // SAFETY: detached, and no title code holds it yet.
                unsafe { dll.unload() };
            }
            Err(error)
        })
    }
}

/// The Windows loader lock's shape: one thread at a time, re-entered by
/// the thread that holds it.
#[derive(Default)]
struct LoaderLock {
    owner: std::sync::Mutex<(Option<std::thread::ThreadId>, usize)>,
    free: std::sync::Condvar,
}

impl LoaderLock {
    fn hold<T>(&self, f: impl FnOnce() -> T) -> T {
        let me = std::thread::current().id();
        let lock = || self.owner.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut owner = lock();
            while owner.0.is_some_and(|o| o != me) {
                owner = self.free.wait(owner).unwrap_or_else(|e| e.into_inner());
            }
            *owner = (Some(me), owner.1 + 1);
        }
        let result = f();
        let mut owner = lock();
        owner.1 -= 1;
        if owner.1 == 0 {
            owner.0 = None;
            self.free.notify_one();
        }
        result
    }
}

/// The prompt style `VIGILANTE_PROMPTS=auto` picks, once at start: key caps when
/// mouse & keyboard is asked for (`VIGILANTE_CONTROLS=mnk`) or no controller is
/// connected, PlayStation symbols for a DualSense/DS4, else the stock Xbox
/// prompts (`None`).
fn auto_prompt_style() -> Option<vg_game::prompts::Style> {
    use vg_hle::modules::gameinput::{self, mouse::ControlsMode};
    let mode = gameinput::mouse::controls_mode();
    let style = pick_prompt_style(
        mode,
        gameinput::playstation_pad_present,
        gameinput::xinput_pad_present,
    );
    tracing::info!(
        controls = match mode {
            ControlsMode::Mnk => "mnk",
            ControlsMode::Pad => "pad",
            ControlsMode::Auto => "auto",
        },
        style = match style {
            Some(vg_game::prompts::Style::KeyCaps) => "key caps",
            Some(vg_game::prompts::Style::PlayStation) => "PlayStation",
            None => "Xbox",
        },
        "prompts: VIGILANTE_PROMPTS=auto picked the button style"
    );
    style
}

/// [`auto_prompt_style`]'s choice; the pad checks are asked only when needed
/// (an empty XInput slot is slow to answer).
fn pick_prompt_style(
    mode: vg_hle::modules::gameinput::mouse::ControlsMode,
    playstation_pad: impl FnOnce() -> bool,
    xinput_pad: impl FnOnce() -> bool,
) -> Option<vg_game::prompts::Style> {
    use vg_game::prompts::Style;
    use vg_hle::modules::gameinput::mouse::ControlsMode;
    if mode == ControlsMode::Mnk {
        Some(Style::KeyCaps)
    } else if playstation_pad() {
        Some(Style::PlayStation)
    } else if mode == ControlsMode::Pad || xinput_pad() {
        None
    } else {
        Some(Style::KeyCaps)
    }
}

#[cfg(test)]
mod prompt_style_tests {
    use super::pick_prompt_style;
    use vg_game::prompts::Style;
    use vg_hle::modules::gameinput::mouse::ControlsMode;

    #[test]
    fn mouse_and_keyboard_asked_for_shows_key_caps_even_with_pads() {
        assert_eq!(pick_prompt_style(ControlsMode::Mnk, || true, || true), Some(Style::KeyCaps));
    }

    #[test]
    fn playstation_pad_shows_playstation_symbols() {
        assert_eq!(pick_prompt_style(ControlsMode::Auto, || true, || false), Some(Style::PlayStation));
        assert_eq!(pick_prompt_style(ControlsMode::Pad, || true, || false), Some(Style::PlayStation));
    }

    #[test]
    fn xbox_pad_or_pad_mode_keeps_xbox_prompts() {
        assert_eq!(pick_prompt_style(ControlsMode::Auto, || false, || true), None);
        assert_eq!(pick_prompt_style(ControlsMode::Pad, || false, || false), None);
    }

    #[test]
    fn no_controller_shows_key_caps() {
        assert_eq!(pick_prompt_style(ControlsMode::Auto, || false, || false), Some(Style::KeyCaps));
    }

    #[test]
    fn mnk_never_asks_about_pads() {
        let style = pick_prompt_style(
            ControlsMode::Mnk,
            || panic!("PlayStation check asked"),
            || panic!("XInput check asked"),
        );
        assert_eq!(style, Some(Style::KeyCaps));
    }
}

/// The start options chosen in the settings menu (its own file beside the
/// title's settings file, `vg_hle::settings`): each variable the
/// environment does not set is set from it, each budget the command line
/// does not give is taken from it. Also reads NVIDIA's shader heap for the
/// menu. Run before anything reads them (the advisor, the mods, the title).
pub fn menu_choices(exe: &Path, stream: Option<u64>, card: Option<u64>) -> (Option<u64>, Option<u64>) {
    #[cfg(windows)]
    {
        let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let heap = own.as_deref().and_then(crate::nvprofile::query_heap_mb).or_else(|| crate::nvprofile::query_heap_mb("vigilante.exe"));
        vg_hle::settings::shader_heap_is(heap);
    }
    let Ok(cfg) = vg_core::Config::load() else { return (stream, card) };
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    let manifest = std::fs::read_to_string(title_dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = vg_hle::runtime::Title::from_manifest(&manifest);
    let Ok(storage) = cfg.data_subdir(&format!("{:08X}/storage", title.id)) else { return (stream, card) };
    let settings = storage.with_file_name("settings.ini");
    let value = |key: &str| vg_hle::settings::menu_value(&settings, key);
    // The F3 card's body follows the menu's see-through choice (percent).
    if let Some(see) = value("see").and_then(|v| v.parse::<u8>().ok()) {
        vg_gpu::overlay::set_card_see_through(see);
    }
    let vars: [(&str, &'static str, fn(&str) -> Option<&'static str>); 11] = [
        ("prompts", "VIGILANTE_PROMPTS", |v| match v {
            "xbox" => Some("xbox"),
            "playstation" => Some("playstation"),
            "keys" => Some("keys"),
            _ => None,
        }),
        ("ds_triggers", "VIGILANTE_DS_TRIGGERS", |v| (v == "1").then_some("1")),
        ("mfg_unlocker", "VIGILANTE_MFG_UNLOCKER", |v| (v == "1").then_some("1")),
        ("perf_overlay", "VIGILANTE_PERF_OVERLAY", |v| (v == "1").then_some("1")),
        ("wordmark", "VIGILANTE_WORDMARK", |v| (v == "0").then_some("0")),
        ("even_pace", "VIGILANTE_PACE", |v| (v == "1").then_some("1")),
        ("live_frame_log", "VIGILANTE_DEBUG_LIVE_STREAM_LOG_FRAME", |v| (v == "1").then_some("1")),
        ("advisor", "VIGILANTE_NO_ADVISOR", |v| (v == "0").then_some("1")),
        ("ray_tracing", "VIGILANTE_RT", |v| (v == "0").then_some("0")),
        ("stretch", "VIGILANTE_STRETCH", |v| (v == "1").then_some("1")),
        ("display_mode", "VIGILANTE_DISPLAY_MODE", |v| (v == "borderless").then_some("borderless")),
    ];
    for (key, var, to) in vars {
        if std::env::var_os(var).is_some() {
            continue;
        }
        if let Some(to) = value(key).as_deref().and_then(to) {
            // SAFETY: at the start, before any thread of ours reads the environment.
            unsafe { std::env::set_var(var, to) };
            vg_hle::settings::set_by_menu(var);
            println!("settings       menu: {var}={to}");
        }
    }
    let budget = |key: &str| value(key).and_then(|v| v.parse::<u64>().ok()).filter(|&mb| mb > 0);
    (stream.or_else(|| budget("stream_budget")), card.or_else(|| budget("card_budget")))
}

/// `VIGILANTE_TITLE_WATCHDOG=0`: the title's watchdog is told to quit. It ends
/// the process when its heartbeat has not changed for 30 one-second ticks,
/// by writing to address 0 (`+0x23cf683`, which reads as a crash); VIgilante
/// feeds the heartbeat while a draw waits for its pipeline, but a stall
/// elsewhere (stream-in, a long driver call) still trips it. In
/// VIctory-NVIDIA every run on an RTX 5060 Laptop that ended at
/// `+0x23cf683` had stood 30 s with its frames stopped first. The flag is
/// set again every half second, as the title may clear it while it starts.
/// Off by default: with it a real hang stays a hang instead of ending.
fn quiet_title_watchdog(base: usize, hash: &blake3::Hash) {
    if !std::env::var("VIGILANTE_TITLE_WATCHDOG").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    let Some(flag) = vg_loader::watchdog_quit_flag(base, hash) else {
        eprintln!("VIGILANTE_TITLE_WATCHDOG=0: the title's watchdog is not where it is in 1.0.2.1; left alone");
        return;
    };
    eprintln!("VIGILANTE_TITLE_WATCHDOG=0: the title's 30 s watchdog is told to quit");
    let started = std::thread::Builder::new().name("vg-watchdog-off".to_owned()).spawn(move || loop {
        // SAFETY: a byte of the image's writable data (the flag the
        // watchdog reads), found by `watchdog_quit_flag`.
        let byte = unsafe { &*(flag as *const std::sync::atomic::AtomicU8) };
        byte.fetch_or(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(500));
    });
    if let Err(error) = started {
        eprintln!("VIGILANTE_TITLE_WATCHDOG=0: the title's watchdog could not be told to quit: {error}");
    }
}

#[cfg(test)]
mod native_ultrawide_tests {
    use vg_game::settings::{SETTINGS, When, is_native_ultrawide, size_of};

    #[test]
    fn native_ultrawide_modes_are_explicit_startup_choices() {
        let setting = SETTINGS
            .iter()
            .find(|s| s.env == Some("VIGILANTE_RESOLUTION"))
            .expect("resolution setting exists");
        assert!(matches!(setting.when, When::Start(_)));
        for (label, expected) in [
            ("2560x1080", (2560, 1080)),
            ("3440x1440", (3440, 1440)),
            ("3840x1080", (3840, 1080)),
            ("3840x1200", (3840, 1200)),
            ("3840x1600", (3840, 1600)),
            ("5120x1440", (5120, 1440)),
        ] {
            let choice = setting.choices.iter().find(|c| c.text == label);
            assert_eq!(choice.map(|c| size_of(c.value)), Some(expected), "{label}");
            assert!(is_native_ultrawide(expected), "{label}");
        }
        for standard in [(1280, 720), (1664, 936), (1920, 1080), (2560, 1440), (3840, 2160)] {
            assert!(!is_native_ultrawide(standard), "{standard:?}");
        }
        for held in ["5120x2160", "7680x2160", "2560x800"] {
            assert!(setting.choices.iter().all(|c| c.text != held), "{held} should not be listed");
        }
    }
}
