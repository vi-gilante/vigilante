//! The launcher window, drawn by hand with GDI in Darner's colours
//! (`theme.rs`): a borderless dark window with a top bar (name, the tabs
//! PLAY / SETTINGS / PROFILES, the GPU chip, minimise and close), the three
//! pages, and a footer with the status and LAUNCH. The pages are painted
//! afresh each time, which also lists the places that react to the mouse
//! (`hits`); drop-downs are a small window of their own (`win_popup`).
//!
//! One thread owns it all. The state is in a thread-local `RefCell`; a
//! handler takes what it needs out of it, lets go before it opens a menu or
//! a box, and takes it again to apply the answer.
//!
//! The parts, one file each: `win_state` (the state), `win_gfx` (drawing
//! helpers), `win_chrome` (painting and the top bar and footer),
//! `win_play`, `win_settings`, `win_profiles` (the pages), `win_start`
//! (set-up and the message loop), `win_proc` (the window procedure),
//! `win_actions` (what a click does), `win_prompt` (the text box),
//! `win_heap` (the NVIDIA shader heap warning and row), `win_vcredist` (the Visual C++ runtime
//! warning and install).

#![allow(clippy::too_many_arguments)]

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

use anyhow::{Result, bail};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Console::FreeConsole;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW};
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use super::scroll::{Press, View};
use super::textfield::{Field, nearest};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_UP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::heap::Heap;
use super::layout::{self, Group, Item};
use super::logview::{Follower, LogView};
use super::profile::{Last, Profile, ProfileStore, STARTS, Stored, start};
use super::theme::{self, Rgb};

#[path = "win_actions.rs"]
mod actions;
#[path = "win_advanced.rs"]
mod advanced;
#[path = "win_chrome.rs"]
mod chrome;
#[path = "win_gfx.rs"]
mod gfx;
#[path = "win_kit.rs"]
mod kit;
#[path = "win_clip.rs"]
mod clip;
#[path = "win_heap.rs"]
mod wheap;
#[path = "win_vcredist.rs"]
mod wruntime;
use super::heap;
#[path = "win_play.rs"]
mod play;
#[path = "win_aa.rs"]
mod aa;
#[path = "win_popup.rs"]
mod popup;
#[path = "win_updatebox.rs"]
mod updatebox;
#[path = "win_prewarm.rs"]
mod prewarm;
#[path = "win_proc.rs"]
mod wproc;
#[path = "win_profiles.rs"]
mod profiles;
#[path = "win_files.rs"]
mod files;
#[path = "win_field.rs"]
mod wfield;
#[path = "win_frame.rs"]
mod wframe;
#[path = "win_mods.rs"]
mod wmods;
#[path = "win_msgbox.rs"]
mod msgbox;
#[path = "win_prompt.rs"]
mod prompt;
#[path = "win_saves.rs"]
mod wsaves;
#[path = "win_scroll.rs"]
mod wscroll;
#[path = "win_settings.rs"]
mod settings;
#[path = "win_setup.rs"]
mod wsetup;
#[path = "win_sessions.rs"]
mod wsessions;
#[path = "win_start.rs"]
mod startup;
#[path = "win_state.rs"]
mod state;
#[cfg(test)]
#[path = "win_tests.rs"]
mod window_tests;
#[cfg(test)]
#[path = "win_kit_stories.rs"]
mod kit_stories;
#[cfg(test)]
#[path = "win_kit_lint.rs"]
mod kit_lint;

use actions::*;
use advanced::*;
use chrome::*;
use gfx::*;
use kit::IconStyle;
use wheap::*;
use wsessions::WM_SESSIONS;
use wsetup::{WM_MIGRATE, WM_SETUP, page_setup};
use play::*;
use popup::*;
use files::files_proc;
use msgbox::msgbox_proc;
use prewarm::prewarm_proc;
use updatebox::updatebox_proc;
use profiles::*;
use prompt::*;
use settings::*;
use wsaves::page_saves;
use wmods::page_mods;
use startup::*;
use wfield::Typed;
use state::*;
use wproc::*;

/// The window's size before scaling.
const W: i32 = 1344;
const H: i32 = 864;
const TOP: i32 = 56;
const FOOT: i32 = 84;
const ROW_H: i32 = 68;

// Control styles used by the small text box.
const BS_PUSHBUTTON: u32 = 0;
const BS_DEFPUSHBUTTON: u32 = 1;
const ES_MULTILINE: u32 = 4;
const ES_AUTOVSCROLL: u32 = 0x40;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_WANTRETURN: u32 = 0x1000;
const WM_MOUSELEAVE: u32 = 0x2A3;
// DrawText flags.
const DT_CENTER: u32 = 1;
const DT_RIGHT: u32 = 2;
const DT_VCENTER: u32 = 4;
const DT_RTLREADING: u32 = 0x20000;
const DT_WORDBREAK: u32 = 0x10;
const DT_SINGLELINE: u32 = 0x20;
const DT_NOPREFIX: u32 = 0x800;
const DT_END_ELLIPSIS: u32 = 0x8000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Play,
    Settings,
    Mods,
    Profiles,
    Saves,
    Setup,
    Advanced,
    Sessions,
}
const PAGES: [(Page, &str); 8] = [
    (Page::Play, "PLAY"),
    (Page::Settings, "SETTINGS"),
    (Page::Mods, "MODS"),
    (Page::Profiles, "PROFILES"),
    (Page::Saves, "SAVES"),
    (Page::Setup, "SETUP"),
    (Page::Advanced, "ADVANCED"),
    (Page::Sessions, "SESSIONS"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Tab(Page),
    GpuChip,
    Minimize,
    Close,
    Launch,
    Browse,
    ProfileCell,
    /// The profile chip on the PLAY banner: the same drop-down.
    ProfileChip,
    DisplayCell,
    CacheCell,
    TargetCell,
    Group(usize),
    /// MODS page: the list, a mod's switch, a switch or drop-down of it, its page and its file.
    ModPick(usize),
    ModSwitch(usize, bool),
    ModSet(usize, usize, bool),
    ModDrop(usize, usize),
    ModLink(usize),
    ModFile(usize),
    /// The download button of a mod that has one (VISE).
    ModGet(usize),
    /// A settings row (hovering it sets the help panel).
    Row(usize, usize),
    Drop(usize, usize),
    Seg(usize, usize, bool),
    Bindings(usize, usize),
    /// Basics: set the suggested memory budgets (only on this click).
    ApplyPreset,
    ProfSel(usize),
    /// SESSIONS page: a row of the list, the chosen session's log, its summary to the clipboard.
    SessRow(usize),
    SessOpenLog,
    SessCopy,
    /// Settings page: put one option back to the base's value; show only the overrides.
    ResetRow(usize, usize),
    OverrideFilter,
    /// Profiles page: a profile derived from the selected one; another base for it; no base.
    ProfDerive,
    ProfRebase,
    ProfStandalone,
    New,
    Rename,
    Duplicate,
    Export,
    UpdateCheck,
    LangDrop,
    Import,
    Delete,
    HeapSize,
    HeapSet,
    HeapRefresh,
    /// The PLAY page's warning button.
    HeapFix,
    /// The Visual C++ warning's button.
    RuntimeFix,
    /// The driver warning's button: NVIDIA's page in the browser.
    DriverPage,
    SkipLauncher,
    PathBrowse(super::setup::Dir),
    PathDefault(super::setup::Dir),
    CreateAll,
    /// The cache-archive row: look again, move the cache into the archive, stop.
    MigScan,
    MigStart,
    MigCancel,
    Install(usize),
    InstallAll,
    /// A row of the ADVANCED page (an index into the rows shown), its cross, and the tools.
    EnvRow(usize),
    EnvClear(usize),
    EnvFilter,
    EnvFilterClear,
    EnvOnlySet,
    EnvGroup,
    EnvAdd,
    EnvClearAll,
    /// The pre-warm box: start the game, or stop the compile and start it.
    PrewarmLaunch,
    /// The text box's two buttons.
    PromptOk,
    /// The PLAY page's pre-warm shortcut: on or off for the profile.
    PrewarmCell,
    PromptCancel,
    PrewarmSkip,
    /// The message box's buttons, by position.
    MsgButton(usize),
    /// The file picker: a row, Up, a drive, the all-files switch, OK, Cancel.
    FileRow(usize),
    FileUp,
    FileDrive(u8),
    FileAll,
    FileOk,
    FileCancel,
    /// The name field of the picker that saves.
    FileName,
    /// The close button of a box's title band.
    FrameClose,
    /// The SAVES page: a row of the library, load it, load a zip, fetch the list, restore, the two folders.
    SaveRow(usize),
    SaveLoad,
    SaveZip,
    SaveFetch,
    SaveRestore,
    SaveOpen,
    SaveBackups,
    /// The PLAY page: keep the launcher open while the game runs, and hide the log pane.
    KeepOpen,
    LogHide,
    LogShow,
    /// The scrollbar of the page shown (or of a list window), and the log's way back to the newest line.
    ScrollBar,
    LogEnd,
    /// The PLAY page's command box for a running Server/Online server.
    CommandBox,
    /// The Send button next to the command box (Enter does the same).
    LogSend,
    /// One chip of the log filter, by its place in `win_saves::CHIPS`.
    LogFilter(u8),
    /// LAUNCH's place while a Server/Online server runs: asks it to stop, and after a few seconds ends it.
    StopServer,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn rgb(c: Rgb) -> u32 {
    u32::from(c.0) | u32::from(c.1) << 8 | u32::from(c.2) << 16
}

fn loword(v: usize) -> u32 {
    (v & 0xFFFF) as u32
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn run(start: Option<super::Start>) -> Result<()> {
    super::i18n::init();
    startup::run(start)
}
