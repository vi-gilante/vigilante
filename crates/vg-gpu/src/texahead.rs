//! Host copies of title textures made ahead of their first use (`VIGILANTE_TEXTURE_AHEAD=1`).
//!
//! A title texture's host copy is made when something first uses it, on the thread that records
//! that use (`resource::hosted`): a committed texture takes up to a second to allocate when the
//! card's memory is under pressure, and the frame waits. The title makes the same few large
//! textures again and again (render targets, depth buffers, streaming sheets), so a description
//! asked for twice within a minute is kept made ahead by a thread of its own, as many as were asked
//! within the minute (at most `VIGILANTE_TEXTURE_AHEAD_MAX`, 16), and within `VIGILANTE_TEXTURE_AHEAD_MB`
//! (1536) of card memory in all. One not taken in 5 minutes is let go. Off, nothing here runs.
//!
//! Four more options, each off (or at today's value) unless set, each independent:
//! `VIGILANTE_TEXTURE_AHEAD_CARD=1` makes one ahead only where the card's budget has room for it
//! (`cardmem::may_place`); `VIGILANTE_TEXTURE_AHEAD_BIG=1` makes one more at once after a miss of a
//! description over 8 MB, and keeps the descriptions earlier runs saw eligible past the first
//! minute; `VIGILANTE_TEXTURE_AHEAD_DEEP=1` keeps as many ahead as were asked (not half) and gives
//! textures over 16 MB a worker of their own; `VIGILANTE_TEXTURE_AHEAD_LET_GO_S` is how long one not
//! taken is kept (300).

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

/// What a made-ahead texture is made from, and what finds it again.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key(Vec<u64>);

impl Key {
    pub(crate) fn new(d: &D3D12_RESOURCE_DESC1, state: u32, clear: Option<&[u32; 5]>, casts: &[u32]) -> Self {
        let mut k = vec![
            d.Dimension.0 as u64,
            d.Alignment,
            d.Width,
            u64::from(d.Height),
            u64::from(d.DepthOrArraySize),
            u64::from(d.MipLevels),
            d.Format.0 as u64,
            u64::from(d.SampleDesc.Count),
            u64::from(d.SampleDesc.Quality),
            d.Layout.0 as u64,
            d.Flags.0 as u64,
            u64::from(state),
            clear.map_or(0, |_| 1),
        ];
        if let Some(c) = clear {
            k.extend(c.iter().map(|&w| u64::from(w)));
        }
        k.push(casts.len() as u64);
        k.extend(casts.iter().map(|&w| u64::from(w)));
        Self(k)
    }
}

struct Entry {
    desc: D3D12_RESOURCE_DESC1,
    state: u32,
    clear: Option<[u32; 5]>,
    casts: Vec<u32>,
    size: u64,
    /// Asks within the window, and when the window began.
    count: u64,
    since: Instant,
    ready: Vec<(ID3D12Resource, Instant)>,
    /// Put in from an earlier run's file and not asked for since (`VIGILANTE_TEXTURE_AHEAD_BIG`).
    seeded: bool,
    /// A big one missed: one is wanted at once, whatever the count (`VIGILANTE_TEXTURE_AHEAD_BIG`).
    rush: bool,
}

#[derive(Default)]
struct State {
    entries: HashMap<Key, Entry>,
    /// Bytes of the textures made and not taken.
    held: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();
static STARTED: std::sync::Once = std::sync::Once::new();
static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MISSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static DROPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static GATED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const WINDOW: Duration = Duration::from_secs(60);
/// A description over this is "big": a miss of it is made up for at once (`VIGILANTE_TEXTURE_AHEAD_BIG`).
const BIG: u64 = 8 << 20;
/// With `VIGILANTE_TEXTURE_AHEAD_DEEP`, textures over this are made by a worker of their own.
const LANE: u64 = 16 << 20;

fn flag(name: &'static str, cell: &'static OnceLock<bool>) -> bool {
    *cell.get_or_init(|| std::env::var(name).is_ok_and(|v| v == "1"))
}

fn card_gate() -> bool {
    static N: OnceLock<bool> = OnceLock::new();
    flag("VIGILANTE_TEXTURE_AHEAD_CARD", &N)
}

fn big_option() -> bool {
    static N: OnceLock<bool> = OnceLock::new();
    flag("VIGILANTE_TEXTURE_AHEAD_BIG", &N)
}

fn deep() -> bool {
    static N: OnceLock<bool> = OnceLock::new();
    flag("VIGILANTE_TEXTURE_AHEAD_DEEP", &N)
}

/// How long a made-ahead texture that is not taken is kept.
fn let_go() -> Duration {
    static N: OnceLock<Duration> = OnceLock::new();
    *N.get_or_init(|| {
        let s = std::env::var("VIGILANTE_TEXTURE_AHEAD_LET_GO_S").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(300);
        Duration::from_secs(s.max(1))
    })
}

/// How many of a description to hold ready when `count` were asked within the window.
fn target(count: u64, deep: bool, max: u64) -> u64 {
    if deep { count.clamp(2, max.max(2)) } else { (count / 2).clamp(1, max.max(1)) }
}

/// Whether a description is to be made one more of: asked twice within the window (a seeded one
/// stays eligible with `big_opt`) and under its target, or a big one that just missed.
fn eligible(age: Duration, count: u64, ready: u64, rush: bool, seeded: bool, big_opt: bool, deep: bool, max: u64) -> bool {
    let fresh = age <= WINDOW || (big_opt && seeded);
    (fresh && count >= 2 && ready < target(count, deep, max)) || (rush && ready == 0)
}

/// Whether the worker of `lane` makes a texture of `size`: one worker makes all, or with `deep`
/// lane 0 the textures up to 16 MB and lane 1 the larger ones.
fn lane_takes(deep: bool, lane: u8, size: u64) -> bool {
    if !deep { lane == 0 } else if lane == 0 { size <= LANE } else { size > LANE }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VIGILANTE_TEXTURE_AHEAD").is_ok_and(|v| v == "1"))
}

fn max_each() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| std::env::var("VIGILANTE_TEXTURE_AHEAD_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(16))
}

fn budget() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("VIGILANTE_TEXTURE_AHEAD_MB").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(1536) << 20
    })
}

/// A texture made ahead for `key`, if one is there.
pub(crate) fn take(key: &Key) -> Option<ID3D12Resource> {
    use std::sync::atomic::Ordering::Relaxed;
    start();
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.as_mut()?;
    let taken = state.entries.get_mut(key).and_then(|e| e.ready.pop().map(|(t, _)| (t, e.size)));
    match taken {
        Some((t, size)) => {
            state.held = state.held.saturating_sub(size);
            drop(guard);
            let n = TAKEN.fetch_add(1, Relaxed) + 1;
            if n == 1 || n % 200 == 0 {
                tracing::info!(
                    taken = n,
                    made = MADE.load(Relaxed),
                    missed = MISSED.load(Relaxed),
                    dropped_unused = DROPPED.load(Relaxed),
                    held_back_by_card = GATED.load(Relaxed),
                    missed_total_ms = MISS_US.load(Relaxed) / 1000,
                    missed_longest_ms = MISS_MAX_US.load(Relaxed) / 1000,
                    "texture ahead: host copies taken from those made ahead"
                );
            }
            WAKE.notify_all();
            Some(t)
        }
        None => None,
    }
}

static MISS_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MISS_MAX_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long making a texture that was not ready ahead took (on the title's thread); the slow ones are named.
pub(crate) fn missed_took(took: Duration, desc: &D3D12_RESOURCE_DESC1) {
    use std::sync::atomic::Ordering::Relaxed;
    let us = took.as_micros() as u64;
    MISS_US.fetch_add(us, Relaxed);
    MISS_MAX_US.fetch_max(us, Relaxed);
    if us >= 20_000 {
        tracing::info!(
            ms = us / 1000,
            width = desc.Width,
            height = desc.Height,
            depth_or_array = desc.DepthOrArraySize,
            mips = desc.MipLevels,
            format = desc.Format.0,
            flags = desc.Flags.0,
            "texture ahead: a texture not made ahead took long on the title's thread"
        );
    }
}

/// A host copy of this description was needed (`was_ahead`: it came from [`take`]); says what to keep ahead.
pub(crate) fn asked(
    key: &Key,
    desc: &D3D12_RESOURCE_DESC1,
    state: u32,
    clear: Option<[u32; 5]>,
    casts: &[u32],
    was_ahead: bool,
    size: impl FnOnce() -> u64,
) {
    if !was_ahead {
        MISSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    start();
    let now = Instant::now();
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(State::default);
    if !st.entries.contains_key(key) {
        let size = size();
        remember(key, size);
        st.entries.insert(
            key.clone(),
            Entry {
                desc: *desc,
                state,
                clear,
                casts: casts.to_vec(),
                size,
                count: 0,
                since: now,
                ready: Vec::new(),
                seeded: false,
                rush: false,
            },
        );
    }
    if let Some(e) = st.entries.get_mut(key) {
        if now.duration_since(e.since) > WINDOW {
            // A description an earlier run saw keeps its count when it is asked for again (`BIG`).
            if !(big_option() && e.seeded) {
                e.count = 0;
            }
            e.since = now;
        }
        e.seeded = false;
        e.count += 1;
        if !was_ahead && big_option() && e.size >= BIG {
            e.rush = true;
        }
        if e.count.is_power_of_two() && e.count >= 2 {
            let (k, c, s) = (key.clone(), e.count, e.size);
            drop(guard);
            remember_count(&k, c, s);
            WAKE.notify_all();
            return;
        }
    }
    drop(guard);
    WAKE.notify_all();
}

const FILE: &str = "texture-ahead.txt";

fn start() {
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("larp-texture-ahead".into()).spawn(|| worker(0));
        if deep() {
            let _ = std::thread::Builder::new().name("larp-texture-ahead-big".into()).spawn(|| worker(1));
        }
    });
}

/// A line per description and count reached: `count size key words…`; the largest count of a key is the one kept.
fn remember_count(key: &Key, count: u64, size: u64) {
    use std::io::Write;
    let Some(dir) = crate::pipeline::cache_dir() else { return };
    let words: Vec<String> = key.0.iter().map(u64::to_string).collect();
    let line = format!("{count} {size} {}\n", words.join(" "));
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(FILE)).and_then(|mut f| f.write_all(line.as_bytes()));
}

fn remember(key: &Key, size: u64) {
    remember_count(key, 1, size);
}

/// The descriptions earlier runs asked for, most asked first, put in as if asked: made ahead from the start.
fn seed() {
    let Some(dir) = crate::pipeline::cache_dir() else { return };
    let Ok(text) = std::fs::read_to_string(dir.join(FILE)) else { return };
    let mut best: HashMap<Vec<u64>, (u64, u64)> = HashMap::new();
    for line in text.lines() {
        let words: Vec<u64> = line.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        if words.len() < 16 {
            continue;
        }
        let (count, size, key) = (words[0], words[1], words[2..].to_vec());
        let e = best.entry(key).or_insert((0, size));
        e.0 = e.0.max(count);
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(State::default);
    let now = Instant::now();
    for (k, (count, size)) in best {
        // The key's words in order: see [`Key::new`].
        if k.len() < 14 {
            continue;
        }
        let has_clear = k[12] == 1;
        let at = 13 + if has_clear { 5 } else { 0 };
        if k.len() < at + 1 {
            continue;
        }
        let n = k[at] as usize;
        if k.len() != at + 1 + n {
            continue;
        }
        let clear = has_clear.then(|| {
            let mut c = [0u32; 5];
            for (i, w) in k[13..18].iter().enumerate() {
                c[i] = *w as u32;
            }
            c
        });
        let casts: Vec<u32> = k[at + 1..].iter().map(|&w| w as u32).collect();
        let state = k[11] as u32;
        let desc = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION(k[0] as i32),
            Alignment: k[1],
            Width: k[2],
            Height: k[3] as u32,
            DepthOrArraySize: k[4] as u16,
            MipLevels: k[5] as u16,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(k[6] as i32),
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: k[7] as u32, Quality: k[8] as u32 },
            Layout: D3D12_TEXTURE_LAYOUT(k[9] as i32),
            Flags: D3D12_RESOURCE_FLAGS(k[10] as i32),
            SamplerFeedbackMipRegion: D3D12_MIP_REGION::default(),
        };
        st.entries.entry(Key(k)).or_insert(Entry {
            desc,
            state,
            clear,
            casts,
            size,
            count: count.max(2),
            since: now,
            ready: Vec::new(),
            seeded: true,
            rush: false,
        });
    }
}

fn worker(lane: u8) {
    use std::sync::atomic::Ordering::Relaxed;
    if lane == 0 {
        seed();
    }
    // Below the title's threads: this is made in the background.
    // SAFETY: the current thread's pseudo handle.
    unsafe {
        windows_sys::Win32::System::Threading::SetThreadPriority(
            windows_sys::Win32::System::Threading::GetCurrentThread(),
            windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
        );
    }
    loop {
        let job = {
            let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                let now = Instant::now();
                if let Some(st) = guard.as_mut() {
                    let mut freed = 0;
                    for e in st.entries.values_mut() {
                        let before = e.ready.len();
                        e.ready.retain(|(_, at)| now.duration_since(*at) < let_go());
                        let n = (before - e.ready.len()) as u64;
                        freed += n * e.size;
                        DROPPED.fetch_add(n, Relaxed);
                    }
                    st.held = st.held.saturating_sub(freed);
                    let held = st.held;
                    let pick = st
                        .entries
                        .iter()
                        .filter(|(_, e)| {
                            lane_takes(deep(), lane, e.size)
                                && eligible(
                                    now.duration_since(e.since),
                                    e.count,
                                    e.ready.len() as u64,
                                    e.rush,
                                    e.seeded,
                                    big_option(),
                                    deep(),
                                    max_each(),
                                )
                                && held + e.size <= budget()
                        })
                        .max_by_key(|(_, e)| e.count)
                        .map(|(k, e)| (k.clone(), e.desc, e.state, e.clear, e.casts.clone(), e.size));
                    if pick.is_some() {
                        break pick;
                    }
                }
                guard = WAKE.wait_timeout(guard, Duration::from_secs(2)).unwrap_or_else(|e| e.into_inner()).0;
            }
        };
        let Some((key, desc, state, clear, casts, size)) = job else { continue };
        // With the card gate, one is made only where the card's budget has room; else tried again soon.
        if card_gate() && !crate::cardmem::may_place(size) {
            GATED.fetch_add(1, Relaxed);
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let made = commit(&desc, state, clear.as_ref(), &casts);
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(st) = guard.as_mut() else { continue };
        if let Some(e) = st.entries.get_mut(&key) {
            e.rush = false;
        }
        match made {
            Some(t) => {
                if let Some(e) = st.entries.get_mut(&key) {
                    e.ready.push((t, Instant::now()));
                    st.held += size;
                    MADE.fetch_add(1, Relaxed);
                }
            }
            None => {
                // Not made: not tried again for this description.
                if let Some(e) = st.entries.get_mut(&key) {
                    e.count = 0;
                }
            }
        }
    }
}

fn commit(desc: &D3D12_RESOURCE_DESC1, state: u32, clear: Option<&[u32; 5]>, casts: &[u32]) -> Option<ID3D12Resource> {
    let host = crate::host::host()?;
    let device = host.device10()?;
    let formats: Vec<windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT> =
        casts.iter().map(|&f| windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(f as i32)).collect();
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut texture: Option<ID3D12Resource> = None;
    // SAFETY: as `resource::host_texture`'s committed creation, with the same arguments.
    let made = unsafe {
        device.CreateCommittedResource3(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            desc,
            D3D12_BARRIER_LAYOUT(state as i32),
            clear.map(|v| std::ptr::from_ref(v).cast()),
            None::<&ID3D12ProtectedResourceSession>,
            (!formats.is_empty()).then_some(formats.as_slice()),
            &mut texture,
        )
    };
    made.ok().and(texture)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn the_target_is_half_the_asks_unless_deep() {
        assert_eq!(target(2, false, 16), 1);
        assert_eq!(target(10, false, 16), 5);
        assert_eq!(target(100, false, 16), 16);
        assert_eq!(target(2, true, 16), 2);
        assert_eq!(target(10, true, 16), 10);
        assert_eq!(target(100, true, 16), 16);
        assert_eq!(target(1, true, 16), 2);
    }

    #[test]
    fn one_is_made_only_for_a_description_asked_twice_within_the_window() {
        assert!(!eligible(MIN, 1, 0, false, false, false, false, 16));
        assert!(eligible(MIN, 2, 0, false, false, false, false, 16));
        assert!(!eligible(MIN, 2, 1, false, false, false, false, 16));
        assert!(!eligible(MIN * 2, 4, 0, false, false, false, false, 16));
    }

    #[test]
    fn a_seeded_description_outlives_the_window_only_with_big() {
        let late = MIN * 5;
        assert!(!eligible(late, 2, 0, false, true, false, false, 16));
        assert!(eligible(late, 2, 0, false, true, true, false, 16));
        // Asked for since: it is no longer seeded and ages out as before.
        assert!(!eligible(late, 2, 0, false, false, true, false, 16));
    }

    #[test]
    fn a_missed_big_one_is_made_at_once_whatever_the_count() {
        assert!(eligible(MIN * 9, 1, 0, true, false, true, false, 16));
        // Not while one is already ready.
        assert!(!eligible(MIN * 9, 1, 1, true, false, true, false, 16));
    }

    #[test]
    fn deep_gives_big_textures_a_worker_of_their_own() {
        assert!(lane_takes(false, 0, 64 << 20));
        assert!(!lane_takes(false, 1, 64 << 20));
        assert!(lane_takes(true, 0, 16 << 20));
        assert!(!lane_takes(true, 0, (16 << 20) + 1));
        assert!(lane_takes(true, 1, (16 << 20) + 1));
        assert!(!lane_takes(true, 1, 4 << 20));
    }
}
