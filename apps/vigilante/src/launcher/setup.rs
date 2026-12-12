//! What makes the launcher stand on its own: where the VIgilante folders are
//! (home, shader cache, saves), the folders and files a first run needs,
//! and the upscaler components (DLSS, Streamline, FSR, the D3D12 runtime)
//! that can be fetched into the folders VIgilante looks in.
//!
//! The logic is plain data and `std`, so it is tested here; the window
//! (`win_setup.rs`) only shows it and asks before anything is created or
//! downloaded.
//!
//! Downloads go through the launcher's own WinHTTP client (`http.rs`) and zips are
//! opened by PowerShell (`System.IO.Compression`), so no HTTP or zip crate
//! comes into the binary. Every source is the vendor's own public
//! repository or package feed, over https.

use std::sync::atomic::{AtomicBool, Ordering};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use vg_core::shader_folders;

/// The file beside `vigilante.exe` that holds the chosen folders.
pub const PATHS_FILE: &str = "launcher-paths.ini";

/// The folders VIgilante works in. `home` holds `logs`, `options.ini` and
/// `game-dir.txt` and is where VIgilante runs from; `cache` the shaders and
/// pipelines (deletable); `data` saves, settings and crash logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub home: PathBuf,
    pub cache: PathBuf,
    pub data: PathBuf,
    /// True where the value was chosen (not the default beside `home`).
    pub chosen: [bool; 3],
}

/// Which of the three folders (an index into the rows of the page).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Home,
    Cache,
    Data,
}

pub const DIRS: [(Dir, &str, &str, &str); 3] = [
    (Dir::Home, "VIgilante home", "home", "Logs, options.ini and the game folder note. VIgilante runs from here."),
    (Dir::Cache, "Shader cache", "cache", "Compiled shaders and pipelines. Large; safe to delete, it is rebuilt."),
    (Dir::Data, "Saves and settings", "data", "The title's saves, settings.ini and crash logs. Back this one up."),
];

impl Paths {
    /// The folders for the `bin` folder `vigilante.exe` is in: the chosen ones from
    /// `launcher-paths.ini`, else the environment, else the defaults beside the
    /// folder above `bin`.
    pub fn load(bin: &Path) -> Paths {
        let text = std::fs::read_to_string(bin.join(PATHS_FILE)).unwrap_or_default();
        Paths::from_text(bin, &text, |k| std::env::var(k).ok())
    }

    pub fn from_text(bin: &Path, text: &str, env: impl Fn(&str) -> Option<String>) -> Paths {
        let above = vg_core::config::home_of(bin);
        let mut ini = std::collections::HashMap::new();
        for line in text.lines() {
            let line = line.split(['#', ';']).next().unwrap_or("").trim();
            if let Some((k, v)) = line.split_once('=') {
                let v = v.trim();
                if !v.is_empty() {
                    ini.insert(k.trim().to_ascii_lowercase(), v.to_owned());
                }
            }
        }
        let home = ini.get("home").map(PathBuf::from).unwrap_or(above);
        let pick = |key: &str, var: &str, default: &str| -> (PathBuf, bool) {
            if let Some(v) = ini.get(key) {
                return (PathBuf::from(v), true);
            }
            if let Some(v) = env(var).filter(|v| !v.trim().is_empty()) {
                return (PathBuf::from(v.trim()), true);
            }
            (home.join(default), false)
        };
        let (cache, c) = pick("cache", "VIGILANTE_CACHE_DIR", "cache");
        let (data, d) = pick("data", "VIGILANTE_DATA_DIR", "data");
        Paths { chosen: [ini.contains_key("home"), c, d], home, cache, data }
    }

    pub fn get(&self, d: Dir) -> &Path {
        match d {
            Dir::Home => &self.home,
            Dir::Cache => &self.cache,
            Dir::Data => &self.data,
        }
    }

    pub fn set(&mut self, d: Dir, p: PathBuf) {
        let n = d as usize;
        match d {
            Dir::Home => {
                // The two that follow `home` move with it unless they were chosen.
                if !self.chosen[1] {
                    self.cache = p.join("cache");
                }
                if !self.chosen[2] {
                    self.data = p.join("data");
                }
                self.home = p;
            }
            Dir::Cache => self.cache = p,
            Dir::Data => self.data = p,
        }
        self.chosen[n] = true;
    }

    /// Back to the default of `d` (beside `home`; `home` beside `bin`'s parent).
    pub fn reset(&mut self, d: Dir, bin: &Path) {
        let above = vg_core::config::home_of(bin);
        match d {
            Dir::Home => {
                self.home = above;
                if !self.chosen[1] {
                    self.cache = self.home.join("cache");
                }
                if !self.chosen[2] {
                    self.data = self.home.join("data");
                }
            }
            Dir::Cache => self.cache = self.home.join("cache"),
            Dir::Data => self.data = self.home.join("data"),
        }
        self.chosen[d as usize] = false;
    }

    /// The text of `launcher-paths.ini`: only what was chosen.
    pub fn to_text(&self) -> String {
        let mut s = String::from("# Written by the VIgilante launcher (Setup page). Delete a line for the default.\n");
        for (d, _, key, _) in DIRS {
            if self.chosen[d as usize] {
                s.push_str(&format!("{key} = {}\n", self.get(d).display()));
            }
        }
        s
    }

    pub fn save(&self, bin: &Path) -> std::io::Result<()> {
        std::fs::write(bin.join(PATHS_FILE), self.to_text())
    }

    /// The variables VIgilante reads for these folders (`VIGILANTE_CACHE_DIR`, `VIGILANTE_DATA_DIR`).
    pub fn env(&self) -> [(&'static str, &Path); 2] {
        [("VIGILANTE_CACHE_DIR", &self.cache), ("VIGILANTE_DATA_DIR", &self.data)]
    }

    pub fn logs(&self) -> PathBuf {
        self.home.join("logs")
    }

    /// What a first run needs that is not there.
    pub fn missing(&self) -> Vec<Missing> {
        let mut m = Vec::new();
        for (path, what) in [(&self.home, "VIgilante home"), (&self.cache, "Shader cache"), (&self.data, "Saves and settings"), (&self.logs(), "Logs")] {
            if !path.is_dir() {
                m.push(Missing::Folder(path.clone(), what));
            }
        }
        let options = self.home.join("options.ini");
        if !options.is_file() {
            m.push(Missing::Options(options));
        }
        m
    }

    /// Makes what `missing` lists. Folders only; files never over an existing one.
    pub fn create(&self) -> Result<usize> {
        let mut made = 0;
        for item in self.missing() {
            match item {
                Missing::Folder(p, _) => {
                    std::fs::create_dir_all(&p).with_context(|| format!("{} not made", p.display()))?;
                }
                Missing::Options(p) => {
                    if let Some(d) = p.parent() {
                        std::fs::create_dir_all(d)?;
                    }
                    std::fs::write(&p, DEFAULT_OPTIONS).with_context(|| format!("{} not written", p.display()))?;
                }
            }
            made += 1;
        }
        Ok(made)
    }
}

/// The components the user said No to at launch (not asked again).
const DECLINED_FILE: &str = "setup-declined.txt";

pub fn declined(bin: &Path) -> Vec<String> {
    std::fs::read_to_string(bin.join(DECLINED_FILE)).unwrap_or_default().lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

pub fn decline(bin: &Path, ids: &[&str]) -> std::io::Result<()> {
    let mut all = declined(bin);
    for id in ids {
        if !all.iter().any(|a| a == id) {
            all.push((*id).to_owned());
        }
    }
    std::fs::write(bin.join(DECLINED_FILE), all.join("\n") + "\n")
}

/// `options.ini` as the package's launch script reads it.
pub const DEFAULT_OPTIONS: &str = "; Read by the launch scripts at each start. frame_rate: 30, 40 or 60.\n; stream_budget: default, or a number of MB (as 2500).\nframe_rate = 60\nstream_budget = default\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    Folder(PathBuf, &'static str),
    Options(PathBuf),
}

impl Missing {
    pub fn describe(&self) -> String {
        match self {
            Missing::Folder(p, what) => format!("{what} folder: {}", p.display()),
            Missing::Options(p) => format!("options.ini: {}", p.display()),
        }
    }
}

/// Which video card makes a component worth fetching without being asked twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Every card.
    Any,
    Nvidia,
    /// Cards that are not NVIDIA's: they have no DLSS, so FSR is their upscaler. Optional on NVIDIA.
    NotNvidia,
    /// Only on the Setup page, never asked for at launch.
    Optional,
}

/// The replacement shaders for NVIDIA and Intel cards, on the release page tagged `shader-replace-nvidia`.
pub const SHADER_REPLACE_URL: &str = "https://git.gtahub.st/johnders/VIgilante/releases/download/shader-replace-nvidia/shader-replace-nvidia.zip";

/// The ones for AMD cards, on the release page tagged `shader-replace-amd`: the same layout.
pub const SHADER_REPLACE_AMD_URL: &str = "https://git.gtahub.st/johnders/VIgilante/releases/download/shader-replace-amd/shader-replace-amd.zip";

static AMD_CARD: AtomicBool = AtomicBool::new(false);

/// The card the game will run on: the one picked in the launcher, else NVIDIA's if the PC has one, else
/// AMD's, else `first`. A processor's own graphics is often listed ahead of the card.
pub fn game_card(pick: &str, adapters: &[String], first: &str) -> String {
    if !pick.is_empty() {
        return pick.to_owned();
    }
    adapters.iter().find(|a| is_nvidia(a)).or_else(|| adapters.iter().find(|a| is_amd(a))).map_or_else(|| first.to_owned(), Clone::clone)
}

/// Told once the launcher knows the card.
pub fn set_card(gpu: &str) {
    AMD_CARD.store(is_amd(gpu), Ordering::Relaxed);
}

fn is_amd(gpu: &str) -> bool {
    let gpu = gpu.to_ascii_lowercase();
    !is_nvidia(&gpu) && ["amd", "radeon"].iter().any(|n| gpu.contains(n))
}

/// Where a component's files come from.
#[derive(Clone, Copy, Debug)]
pub enum Source {
    /// One download for each file: (url, file name).
    Files(&'static [(&'static str, &'static str)]),
    /// A zip, from which the files named are taken wherever they are in it.
    /// `avoid` is a text that a path in the zip must not hold.
    Zip { url: &'static str, files: &'static [&'static str], avoid: &'static [&'static str], need: &'static str },
    /// A zip that is the whole folder (with `manifest.txt`, the list of its files, at its root). Installing
    /// replaces the folder, so it also repairs one with files missing or changed.
    Folder { url: &'static str },
    /// MFG Unlocker: one pinned release, checked by SHA-256, put in `%LOCALAPPDATA%\VIgilante\mfg` (see `mfg.rs`).
    Mfg,
}

#[derive(Clone, Copy, Debug)]
pub struct Component {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// The folder under `bin` that VIgilante is pointed at.
    pub folder: &'static str,
    pub files: &'static [&'static str],
    pub source: Source,
    pub mb: u32,
    pub wanted: Wanted,
}

pub const COMPONENTS: [Component; 6] = [
    Component {
        id: "shaders",
        name: "Replacement shaders",
        about: "The ready shader replacements the game needs, the set for your card (built from VIgilante's own sources; from the VIgilante release page).",
        folder: "shader-replace",
        files: &["manifest.txt"],
        source: Source::Folder { url: SHADER_REPLACE_URL },
        mb: 10,
        wanted: Wanted::Any,
    },
    Component {
        id: "dlss",
        name: "NVIDIA DLSS",
        about: "Super Resolution, Ray Reconstruction and Frame Generation (v310.9.16, NVIDIA/DLSS on GitHub).",
        folder: "dlss",
        files: &["nvngx_dlss.dll", "nvngx_dlssd.dll", "nvngx_dlssg.dll"],
        source: Source::Files(&[
            ("https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/nvngx_dlss.dll", "nvngx_dlss.dll"),
            ("https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/nvngx_dlssd.dll", "nvngx_dlssd.dll"),
            ("https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/nvngx_dlssg.dll", "nvngx_dlssg.dll"),
        ]),
        mb: 113,
        wanted: Wanted::Nvidia,
    },
    Component {
        id: "fsr",
        name: "AMD FidelityFX (FSR)",
        about: "FSR upscaler and frame generation (FidelityFX SDK v2.3.0 prebuilt, GPUOpen on GitHub). Works on any card.",
        folder: "fsr",
        files: &["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"],
        source: Source::Zip {
            url: "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/releases/download/v2.3.0/FidelityFX-Samples-v2.3.0-prebuilt.zip",
            files: &["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"],
            avoid: &["debug", "arm64", "x86/"],
            need: "upscalers/fidelityfx_fsr/",
        },
        mb: 127,
        wanted: Wanted::NotNvidia,
    },
    Component {
        id: "d3d12",
        name: "Direct3D 12 Agility runtime",
        about: "D3D12Core.dll and the debug layers, version 1.620.2 (Microsoft.Direct3D.D3D12 on NuGet).",
        folder: "D3D12",
        files: &["D3D12Core.dll", "d3d12SDKLayers.dll"],
        source: Source::Zip {
            url: "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg",
            files: &["D3D12Core.dll", "d3d12SDKLayers.dll"],
            avoid: &["arm", "x86/", "win32", ".pdb"],
            need: "x64",
        },
        mb: 35,
        wanted: Wanted::Any,
    },
    Component {
        id: "streamline",
        name: "NVIDIA Streamline",
        about: "Optional: only for VIGILANTE_FG_BACKEND=streamline (v2.14.16, NVIDIA-RTX/Streamline on GitHub). A large download.",
        folder: "streamline",
        files: &["sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll", "sl.reflex.dll", "sl.pcl.dll"],
        source: Source::Zip {
            url: "https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip",
            files: &["sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll", "sl.reflex.dll", "sl.pcl.dll"],
            avoid: &["development", "arm", ".pdb"],
            need: "bin/x64",
        },
        mb: 276,
        wanted: Wanted::Optional,
    },
    Component {
        id: "mfg",
        name: "MFG Unlocker (third-party)",
        about: "Optional: only where DLSS frame generation is hidden (RTX 20/30). v1.7.3 by dashdogy, MIT licence.",
        folder: "mfg",
        files: &["winmm.dll"],
        source: Source::Mfg,
        mb: super::mfg::MB,
        wanted: Wanted::Optional,
    },
];

impl Component {
    pub fn dir(&self, bin: &Path) -> PathBuf {
        self.dir_on(bin, AMD_CARD.load(Ordering::Relaxed))
    }

    /// The replacement shaders have a folder for each kind of card.
    fn dir_on(&self, bin: &Path, amd: bool) -> PathBuf {
        match self.source {
            Source::Folder { .. } => bin.join(shader_folders::name(amd)),
            Source::Mfg => super::mfg::local_dir().map_or_else(|| bin.join(self.folder), |l| super::mfg::target(&l).parent().map_or_else(|| bin.join(self.folder), Path::to_path_buf)),
            _ => bin.join(self.folder),
        }
    }

    /// The files of it that are not in its folder.
    pub fn absent(&self, bin: &Path) -> Vec<&'static str> {
        self.absent_on(bin, AMD_CARD.load(Ordering::Relaxed))
    }

    fn absent_on(&self, bin: &Path, amd: bool) -> Vec<&'static str> {
        let dir = self.dir_on(bin, amd);
        if matches!(self.source, Source::Mfg) {
            // Present when the file the game would load is the pinned release.
            return if matches!(super::mfg::status_now(bin), super::mfg::Status::Pinned(_)) { Vec::new() } else { self.files.to_vec() };
        }
        if matches!(self.source, Source::Folder { .. }) {
            // The same search the game makes: another card's folder, or an older revision, is still missing.
            let places = super::shader_places(bin, bin.parent().unwrap_or(bin));
            let current = shader_folders::find(&places, amd).is_some_and(|(_, s)| s == shader_folders::State::Current);
            return if current { Vec::new() } else { self.files.to_vec() };
        }
        self.files.iter().copied().filter(|f| std::fs::metadata(dir.join(f)).map_or(true, |m| m.len() == 0)).collect()
    }

    pub fn installed(&self, bin: &Path) -> bool {
        self.absent(bin).is_empty()
    }

    /// Whether launch should offer it for a card named `gpu`.
    pub fn wanted_for(&self, gpu: &str) -> bool {
        match self.wanted {
            Wanted::Any => true,
            Wanted::Nvidia => is_nvidia(gpu),
            Wanted::NotNvidia => !is_nvidia(gpu),
            Wanted::Optional => false,
        }
    }
}

fn is_nvidia(gpu: &str) -> bool {
    let gpu = gpu.to_ascii_lowercase();
    ["nvidia", "geforce", "rtx"].iter().any(|n| gpu.contains(n))
}

/// Puts the zip at `url` in place of the folder `dir`: unpacked beside it first, so a failed download or
/// unpacking leaves what was there.
fn install_folder(c: &Component, url: &str, dir: &Path, say: &dyn Fn(&str)) -> Result<()> {
    let tmp = std::env::temp_dir().join(format!("vigilante-{}.zip", c.id));
    say(&format!("{}: downloading about {} MB", c.name, c.mb));
    download(url, &tmp)?;
    say(&format!("{}: unpacking", c.name));
    let fresh = dir.with_extension("new");
    let _ = std::fs::remove_dir_all(&fresh);
    std::fs::create_dir_all(&fresh).with_context(|| format!("{} not made", fresh.display()))?;
    let tar = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("tar.exe"), |r| PathBuf::from(r).join("System32").join("tar.exe"));
    let out = quiet(Command::new(tar).arg("-xf").arg(&tmp).arg("-C").arg(&fresh)).output().context("tar.exe not started")?;
    let _ = std::fs::remove_file(&tmp);
    if !out.status.success() || !fresh.join("manifest.txt").is_file() || !shader_folders::complete(&fresh) {
        let _ = std::fs::remove_dir_all(&fresh);
        bail!("unpacking failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let old = dir.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    if dir.exists() {
        std::fs::rename(dir, &old).with_context(|| format!("{} is in use and was not replaced", dir.display()))?;
    }
    if let Err(e) = std::fs::rename(&fresh, dir) {
        let _ = std::fs::rename(&old, dir);
        return Err(e).with_context(|| format!("{} not put in place", dir.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Downloads `url` to `to` (through a `.part` file).
fn download(url: &str, to: &Path) -> Result<()> {
    let part = to.with_extension("download");
    super::http::download(url, &part, 60, &mut |_| {}).context("download failed")?;
    if std::fs::metadata(&part).map_or(true, |m| m.len() < 1024) {
        let _ = std::fs::remove_file(&part);
        bail!("the download of {url} came back empty");
    }
    std::fs::rename(&part, to).with_context(|| format!("{} not put in place", to.display()))
}

/// Puts a component's files in its folder; `say` is told what is happening.
pub fn install(c: &Component, bin: &Path, say: &dyn Fn(&str)) -> Result<()> {
    let dir = c.dir(bin);
    if let Source::Mfg = c.source {
        return super::mfg::install(say, bin).map(|_| ()).map_err(|e| e.context(super::mfg::NAME));
    }
    if let Source::Folder { url } = c.source {
        std::fs::create_dir_all(bin).with_context(|| format!("{} not made", bin.display()))?;
        let url = if AMD_CARD.load(Ordering::Relaxed) { SHADER_REPLACE_AMD_URL } else { url };
        install_folder(c, url, &dir, say)?;
        let left = c.absent(bin);
        if !left.is_empty() {
            bail!("still missing: {}", left.join(", "));
        }
        return Ok(());
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("{} not made", dir.display()))?;
    match c.source {
        Source::Files(files) => {
            for (n, (url, name)) in files.iter().enumerate() {
                say(&format!("{}: downloading {name} ({} of {})", c.name, n + 1, files.len()));
                let part = dir.join(format!("{name}.part"));
                download(url, &part)?;
                std::fs::rename(&part, dir.join(name)).with_context(|| format!("{name} not put in place"))?;
            }
        }
        Source::Zip { url, files, avoid, need } => {
            let tmp = std::env::temp_dir().join(format!("vigilante-{}.zip", c.id));
            say(&format!("{}: downloading about {} MB", c.name, c.mb));
            download(url, &tmp)?;
            say(&format!("{}: unpacking", c.name));
            let out = super::unzip::extract(&tmp, &dir, need, avoid, files);
            let _ = std::fs::remove_file(&tmp);
            if let Err(e) = out {
                for f in files {
                    let _ = std::fs::remove_file(dir.join(format!("{f}.part")));
                }
                bail!("unpacking failed: {e:#}");
            }
            for f in files {
                std::fs::rename(dir.join(format!("{f}.part")), dir.join(f)).with_context(|| format!("{f} not put in place"))?;
            }
        }
        Source::Folder { .. } | Source::Mfg => unreachable!("handled above"),
    }
    let left = c.absent(bin);
    if !left.is_empty() {
        bail!("still missing: {}", left.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_processors_own_graphics_does_not_pick_the_shaders() {
        let both = ["AMD Radeon(TM) Graphics".to_owned(), "NVIDIA GeForce RTX 5070".to_owned()];
        assert_eq!(game_card("", &both, &both[0]), both[1]);
        assert_eq!(game_card("AMD Radeon(TM) Graphics", &both, &both[0]), both[0], "a pick is obeyed");
        let amd = ["Intel(R) Arc(TM) Graphics".to_owned(), "AMD Radeon RX 9070 XT".to_owned()];
        assert_eq!(game_card("", &amd, &amd[0]), amd[1]);
        assert_eq!(game_card("", &[], "GPU unknown"), "GPU unknown");
    }

    #[test]
    fn an_amd_card_needs_the_amd_shader_folder() {
        assert!(is_amd("AMD Radeon RX 6750 XT"));
        assert!(!is_amd("NVIDIA GeForce RTX 4070"));
        assert!(!is_amd("Intel(R) Arc(TM) A770"));
        let bin = std::env::temp_dir().join(format!("vig-amd-shaders-{}", std::process::id())).join("bin");
        let dir = bin.join("shader-replace");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.compute.dxil"), b"x").unwrap();
        std::fs::write(dir.join("manifest.txt"), b"a.compute.dxil\n").unwrap();
        std::fs::write(dir.join(shader_folders::REVISION_FILE), format!("{}\n", shader_folders::NVIDIA_REVISION)).unwrap();
        let shaders = COMPONENTS.iter().find(|c| c.id == "shaders").unwrap();
        assert!(shaders.absent_on(&bin, false).is_empty());
        assert!(!shaders.absent_on(&bin, true).is_empty());
        std::fs::write(dir.join(shader_folders::AMD_MARK), b"AMD\n").unwrap();
        assert!(shaders.absent_on(&bin, true).is_empty());
        let _ = std::fs::remove_dir_all(bin.parent().unwrap());
    }

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_defaults_are_beside_the_folder_above_bin() {
        let p = Paths::from_text(Path::new("C:/Larp/bin"), "", none);
        assert_eq!(p.home, Path::new("C:/Larp"));
        assert_eq!(p.cache, Path::new("C:/Larp/cache"));
        assert_eq!(p.data, Path::new("C:/Larp/data"));
        assert_eq!(p.chosen, [false; 3]);
        assert_eq!(p.to_text().lines().count(), 1, "nothing chosen, nothing written");
    }

    #[test]
    fn the_file_wins_over_the_environment_and_the_environment_over_the_default() {
        let env = |k: &str| (k == "VIGILANTE_CACHE_DIR").then(|| "E:/envcache".to_owned());
        let p = Paths::from_text(Path::new("C:/Larp/bin"), "data = D:/saves # mine\n", env);
        assert_eq!(p.cache, Path::new("E:/envcache"));
        assert_eq!(p.data, Path::new("D:/saves"));
        let p = Paths::from_text(Path::new("C:/Larp/bin"), "cache = F:/c\n", env);
        assert_eq!(p.cache, Path::new("F:/c"));
    }

    #[test]
    fn moving_home_moves_what_was_not_chosen() {
        let mut p = Paths::from_text(Path::new("C:/Larp/bin"), "data = D:/saves\n", none);
        p.set(Dir::Home, PathBuf::from("X:/Elsewhere"));
        assert_eq!(p.cache, Path::new("X:/Elsewhere/cache"));
        assert_eq!(p.data, Path::new("D:/saves"));
        let text = p.to_text();
        assert!(text.contains("home = X:/Elsewhere") && text.contains("data = D:/saves") && !text.contains("cache ="));
        let back = Paths::from_text(Path::new("C:/Larp/bin"), &text, none);
        assert_eq!(back.home, p.home);
        assert_eq!(back.data, p.data);
        p.reset(Dir::Home, Path::new("C:/Larp/bin"));
        assert_eq!(p.home, Path::new("C:/Larp"));
        assert_eq!(p.cache, Path::new("C:/Larp/cache"));
    }

    #[test]
    fn a_first_run_makes_its_folders_and_options_once() {
        let root = std::env::temp_dir().join(format!("vig-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::from_text(&root.join("bin"), "", none);
        let m = p.missing();
        assert_eq!(m.len(), 5, "home, cache, data, logs, options.ini");
        assert_eq!(p.create().unwrap(), 5);
        assert!(p.missing().is_empty());
        std::fs::write(root.join("options.ini"), "frame_rate = 30\n").unwrap();
        assert_eq!(p.create().unwrap(), 0, "an existing options.ini is left alone");
        assert_eq!(std::fs::read_to_string(root.join("options.ini")).unwrap(), "frame_rate = 30\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_declined_component_is_remembered_once() {
        let bin = std::env::temp_dir().join(format!("vig-decl-{}", std::process::id()));
        std::fs::create_dir_all(&bin).unwrap();
        assert!(declined(&bin).is_empty());
        decline(&bin, &["dlss"]).unwrap();
        decline(&bin, &["dlss", "fsr"]).unwrap();
        assert_eq!(declined(&bin), vec!["dlss", "fsr"]);
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn components_know_whether_they_are_there() {
        let bin = std::env::temp_dir().join(format!("vig-comp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bin);
        let d3d = COMPONENTS.iter().find(|c| c.id == "d3d12").unwrap();
        assert!(!d3d.installed(&bin));
        std::fs::create_dir_all(bin.join("D3D12")).unwrap();
        std::fs::write(bin.join("D3D12/D3D12Core.dll"), b"x").unwrap();
        assert_eq!(d3d.absent(&bin), vec!["d3d12SDKLayers.dll"]);
        std::fs::write(bin.join("D3D12/d3d12SDKLayers.dll"), b"x").unwrap();
        assert!(d3d.installed(&bin));
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn a_package_folder_is_whole_when_its_manifest_is_met() {
        let dir = std::env::temp_dir().join(format!("vigilante-folder-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(!shader_folders::complete(&dir), "empty folder");
        std::fs::write(dir.join("a.dxil"), b"x").unwrap();
        assert!(shader_folders::complete(&dir), "no manifest: compiled shaders count");
        std::fs::write(dir.join("manifest.txt"), "a.dxil\nsub/b.dxil\n").unwrap();
        assert!(!shader_folders::complete(&dir), "b.dxil is listed and absent");
        std::fs::write(dir.join("sub").join("b.dxil"), b"y").unwrap();
        assert!(shader_folders::complete(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Needs the network: `cargo test -p vigilante --bin vigilante live_shader_install -- --ignored`.
    #[test]
    #[ignore]
    fn live_shader_install() {
        let bin = std::env::temp_dir().join(format!("vigilante-bin-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bin);
        let c = COMPONENTS.iter().find(|c| c.id == "shaders").unwrap();
        assert!(!c.installed(&bin));
        install(c, &bin, &|_| {}).unwrap();
        assert!(c.installed(&bin));
        let n = std::fs::read_dir(c.dir(&bin)).unwrap().count();
        assert!(n > 100, "{n}");
        assert!(c.dir(&bin).join("heap-2097152").is_dir());
        std::fs::remove_file(c.dir(&bin).join("manifest.txt")).unwrap();
        std::fs::write(c.dir(&bin).join("manifest.txt"), "gone.dxil
").unwrap();
        assert!(!c.installed(&bin), "a listed file is missing: repair is offered");
        install(c, &bin, &|_| {}).unwrap();
        assert!(c.installed(&bin));
        assert!(!c.dir(&bin).with_extension("old").exists() && !c.dir(&bin).with_extension("new").exists());
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn launch_offers_dlss_only_for_nvidia_and_never_streamline() {
        let by = |id: &str| COMPONENTS.iter().find(|c| c.id == id).unwrap();
        assert!(by("dlss").wanted_for("NVIDIA GeForce RTX 4080"));
        assert!(!by("dlss").wanted_for("AMD Radeon RX 6700 XT"));
        assert!(by("fsr").wanted_for("AMD Radeon RX 6700 XT"));
        assert!(!by("fsr").wanted_for("NVIDIA GeForce RTX 5070"));
        assert!(!by("streamline").wanted_for("NVIDIA GeForce RTX 4080"));
        // MFG Unlocker is only ever fetched on a click: never asked at launch, never part of Install missing.
        for gpu in ["NVIDIA GeForce RTX 3060", "NVIDIA GeForce RTX 4070", "AMD Radeon RX 6700 XT", ""] {
            assert!(!by("mfg").wanted_for(gpu), "{gpu}");
        }
    }

    #[test]
    fn every_component_names_each_file_once_in_its_source() {
        for c in COMPONENTS {
            match c.source {
                Source::Files(f) => assert_eq!(f.iter().map(|x| x.1).collect::<Vec<_>>(), c.files, "{}", c.id),
                Source::Zip { files, .. } => assert_eq!(files, c.files, "{}", c.id),
                Source::Folder { .. } | Source::Mfg => {}
            }
        }
    }
}
