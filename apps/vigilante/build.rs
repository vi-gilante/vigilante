//! Exports the two data symbols the D3D12 loader reads to pick the Agility
//! SDK's runtime (`src/agility.rs`), and compiles the replacement shaders.
//!
//! The replacement shaders (`shaders/replace/`, its `README.md`) are loaded
//! by the layer from `target/shader-replace/`, compiled. They are compiled
//! here so that no build of the program leaves them out or behind their
//! sources: each `<16 hex>.<stage>.hlsl` into `<16 hex>.<stage>.dxil` when
//! that is missing or older than the source or than any include (`*.hlsli`,
//! `*.h` under `shaders/`); and a `.views` or `.interface` file beside a
//! source is copied beside the output. A file that fails, or is misnamed,
//! fails the build.
//!
//! The compiler is dxc: the one `DXC` names, else on a Windows host the
//! newest of the Windows Kits, else `dxc` on the path. Flags: `-O3` (dxc's
//! default, stated); validation on, which also writes the container's hash
//! (native D3D12 refuses a container without one outside developer mode);
//! `-Qstrip_reflect` drops the reflection part, which no runtime reads.
//!
//! The script runs again when anything under `shaders/` changes, and when
//! the output folder does: a compiled file taken out of it (to see a fault
//! go with a replacement) is put back by the next build. A build that
//! wrote into that folder is therefore followed by one more run of the
//! script, which writes nothing.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
        println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
        // A `winmm.dll` proxy beside the program is loaded by `mods::load_all`,
        // not while Windows starts the process: mods that read the host's
        // name then see `VIGILANTE_HOST_NAME` (`src/host_name.rs`).
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:winmm.dll");
        // Windows reads `D3D12SDKVersion` when `d3d12.dll` is loaded: on
        // its first use, after `agility::choose` set it in `main`.
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:d3d12.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        // The program names its symbol file without the folder it was built in (the .pdb beside
        // it is still found).
        println!("cargo:rustc-link-arg-bins=/PDBALTPATH:%_PDB%");
        resources();
    }
    replacements();
}

/// The resource script: `assets/vigilante.ico` as icon resource 1 (the file's icon in Explorer, the
/// taskbar and the title bar), the version information Windows shows under Properties > Details, and
/// `assets/vigilante.manifest`.
fn resource_script() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut numbers = version.split(['.', '-']).map(|p| p.parse::<u16>().unwrap_or(0));
    let numbers = [(); 4].map(|()| numbers.next().unwrap_or(0).to_string()).join(",");
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let file = |name: &str| assets.join(name).display().to_string().replace('\\', "/");
    let strings: String = [
        ("CompanyName", "VIgilante project"),
        ("FileDescription", "VIgilante launcher and compatibility layer"),
        ("FileVersion", version),
        ("InternalName", "vigilante"),
        ("LegalCopyright", "GPL-3.0-or-later"),
        ("OriginalFilename", "vigilante.exe"),
        ("ProductName", "VIgilante"),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(key, value)| format!("      VALUE \"{key}\", \"{value}\"\n"))
    .collect();
    format!(
        "1 ICON \"{icon}\"\n\
         1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nFILEOS 0x40004L\nFILETYPE 0x1L\n\
         BEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904b0\"\n    BEGIN\n{strings}    END\n  END\n  \
         BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n\
         1 24 \"{manifest}\"\n",
        icon = file("vigilante.ico"),
        manifest = file("vigilante.manifest"),
    )
}

/// Compiles [`resource_script`] into the program with `rc.exe` of the newest Windows Kit; if there is
/// none the program is built without icon, version information and manifest (a warning says so, and
/// `tools/release.mjs` refuses such a build).
fn resources() {
    println!("cargo:rerun-if-changed=assets/vigilante.ico");
    println!("cargo:rerun-if-changed=assets/vigilante.manifest");
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|version| version.path().join("x64").join("rc.exe"))
        .filter(|exe| exe.is_file())
        .collect();
    found.sort();
    let Some(rc) = found.pop() else {
        println!("cargo:warning=rc.exe was not found: the program is built without its resources");
        return;
    };
    let dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let (script, out) = (dir.join("vigilante.rc"), dir.join("vigilante.res"));
    std::fs::write(&script, resource_script()).expect("the resource script");
    let status = Command::new(rc).arg("/nologo").arg("/fo").arg(&out).arg(&script).status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", out.display()),
        _ => println!("cargo:warning=rc.exe failed: the program is built without its resources"),
    }
}

/// A replacement's stage names and dxc's target profiles.
const STAGES: [(&str, &str); 4] = [("compute", "cs_6_6"), ("pixel", "ps_6_6"), ("vertex", "vs_6_6"), ("mesh", "ms_6_6")];

/// The target profile of a file named `<16 hex>.<stage>` (without its
/// extension); `None` for any other name.
fn profile(name: &str) -> Option<&'static str> {
    let (hash, stage) = name.split_once('.')?;
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    STAGES.iter().find(|(s, _)| *s == stage).map(|(_, p)| *p)
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The newest include under `dir`, by modification time.
fn newest_include(dir: &Path, newest: &mut Option<SystemTime>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            newest_include(&path, newest);
        } else if matches!(path.extension().and_then(|e| e.to_str()), Some("hlsli" | "h")) {
            *newest = (*newest).max(modified(&path));
        }
    }
}

fn dxc() -> PathBuf {
    if let Some(named) = std::env::var_os("DXC").filter(|d| !d.is_empty()) {
        return named.into();
    }
    #[cfg(windows)]
    {
        let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
        let mut found: Vec<PathBuf> = std::fs::read_dir(kits)
            .into_iter()
            .flatten()
            .flatten()
            .map(|version| version.path().join("x64").join("dxc.exe"))
            .filter(|exe| exe.is_file())
            .collect();
        found.sort();
        if let Some(newest) = found.pop() {
            return newest;
        }
    }
    "dxc".into()
}

/// One file compiled; written beside the output and renamed, so a reader
/// never sees half a file, and on failure the old output stays.
fn compile(dxc: &Path, from: &Path, to: &Path, profile: &str, heap_size: Option<u32>, include: Option<&Path>) -> Result<(), String> {
    let part = to.with_extension("dxil.part");
    let mut command = Command::new(dxc);
    command.args(["-nologo", "-T", profile, "-E", "main", "-HV", "2021", "-O3", "-Qstrip_reflect"]);
    if let Some(dir) = include {
        command.arg("-I").arg(dir);
    }
    if let Some(size) = heap_size {
        // No -validator-version pin: dxc 1.8 (the current Windows SDK) rejects
        // 1.9, and the DXIL it emits is what every existing replacement uses.
        command.arg(format!("-DLARP_VIEW_HEAP_SIZE={size}u"));
    }
    let run = command
        .arg(from)
        .arg("-Fo")
        .arg(&part)
        .output()
        .map_err(|e| format!("dxc ({}) did not start: {e}; name the compiler in DXC", dxc.display()))?;
    if !run.status.success() {
        return Err(format!("{}:\n{}", from.display(), String::from_utf8_lossy(&run.stderr)));
    }
    std::fs::rename(&part, to).map_err(|e| format!("{}: {e}", to.display()))
}

fn replacements() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let shaders = repo.join("shaders");
    compile_folder(&shaders, &shaders.join("replace"), &repo.join("target").join("shader-replace"), None);
    // Fixed versions of some replacements, used only where an option asks for them (`shader_replace`,
    // VIGILANTE_LOCAL_SHADOW_FIX): compiled the same way, to their own folder, with the includes of
    // `replace`. Not a replacement folder: nothing reads them unless the option is on.
    let fixes = shaders.join("replace-fixes");
    for entry in std::fs::read_dir(&fixes).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            let name = entry.file_name();
            compile_folder(&shaders, &entry.path(), &repo.join("target").join("shader-replace-fixes").join(name), Some(&shaders.join("replace")));
        }
    }
}

/// The `.hlsl` files of `sources` compiled into `out` (and the wide heap's variants into `out\heap-2097152`);
/// `shaders` is the folder the newest include is looked for in; `extra_include` another folder of includes.
fn compile_folder(shaders: &Path, sources: &Path, out: &Path, extra_include: Option<&Path>) {
    let (sources, out) = (sources.to_path_buf(), out.to_path_buf());
    println!("cargo:rerun-if-changed={}", shaders.display());
    println!("cargo:rerun-if-changed={}", out.display());
    println!("cargo:rerun-if-env-changed=DXC");
    let Ok(entries) = std::fs::read_dir(&sources) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    std::fs::create_dir_all(&out).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
    let mut include = None;
    newest_include(shaders, &mut include);
    let mut compiler: Option<PathBuf> = None;
    let mut failed: Vec<String> = Vec::new();
    for path in &files {
        let (Some(name), Some(kind)) =
            (path.file_stem().and_then(|s| s.to_str()), path.extension().and_then(|e| e.to_str()))
        else {
            continue;
        };
        if !matches!(kind, "hlsl" | "views" | "interface") {
            continue;
        }
        let Some(profile) = profile(name) else {
            failed.push(format!("{}: not named <16 hex digits>.<compute|pixel|vertex|mesh>.{kind}", path.display()));
            continue;
        };
        let from = modified(path);
        if kind != "hlsl" {
            let to = out.join(format!("{name}.{kind}"));
            if modified(&to) < from
                && let Err(e) = std::fs::copy(path, &to)
            {
                failed.push(format!("{}: {e}", to.display()));
            }
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let uses_layout = source.lines().any(|line| line.trim() == "#include \"view_heap_layout.hlsli\"");
        for (dir, wide) in [(out.clone(), false), (out.join("heap-2097152"), true)] {
            if wide && !uses_layout {
                continue;
            }
            std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
            let to = dir.join(format!("{name}.dxil"));
            if modified(&to).is_some_and(|made| Some(made) >= from && Some(made) >= include) {
                continue;
            }
            if let Err(e) = compile(compiler.get_or_insert_with(dxc), path, &to, profile, uses_layout.then_some(if wide { 2_097_152 } else { 1_000_000 }), extra_include) {
                failed.push(e);
            }
        }
    }
    assert!(failed.is_empty(), "replacement shaders:\n{}", failed.join("\n"));
}
