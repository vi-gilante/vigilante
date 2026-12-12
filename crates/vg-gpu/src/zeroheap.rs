//! Host buffers that must start zeroed, cut from heaps of ours that were made zeroed: the
//! card's own copies of title memory (`crate::shadow` `owned_copy`, where the alias pool does
//! not place them) and the copies of buffer objects (`uploaded_copy`).
//!
//! Each was a committed buffer, a kernel allocation of its own: 0.35 ms each on an 8-core
//! tester's PC (2,831 + 2,362 of them in one 2.6 s hitch at a movie's start, on the title's
//! threads), 0.17 ms on a 4090. A buffer placed in a heap that is there already costs some
//! 20 µs. `crate::heaps` cannot hold them: its pieces are taken again with what the buffer
//! before held, and these are read where nothing was written.
//!
//! So a heap here is made zeroed (no `D3D12_HEAP_FLAG_CREATE_NOT_ZEROED`) and cut from its
//! start to its end, each piece once: a piece let go is never taken again, so every buffer
//! placed here starts on zeros, as a committed one does. A full heap is left to its buffers:
//! each holds it (private data of the buffer, [`Piece`]), and the host releases it with the
//! last. The thread below keeps the next heap made ahead, so the title's threads seldom make
//! one.
//!
//! **What it may waste.** A heap lives while any of its buffers does, also with the rest of it
//! let go. Where those bytes (heaps alive, less the buffers alive in them and the current
//! heap's free end) pass [`waste_limit`], buffers are committed again, as before, until enough
//! heaps have gone. Buffers over [`MOST`] are committed too.
//!
//! From veccnf (c5c3d132). **Switches.** `VIGILANTE_ZEROED_HEAPS=1` turns it on (here it is off: every such buffer
//! is committed, as before; veccnf has it on).
//! `VIGILANTE_ZEROED_HEAPS_WASTE_MB=<MB>` (default 512): the bytes left unused in heaps kept alive.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// A heap's size.
const HEAP: u64 = 64 << 20;
/// The largest buffer placed here (larger ones are committed).
pub(crate) const MOST: u64 = 8 << 20;
/// What a buffer is placed on.
const STEP: u64 = 64 << 10;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VIGILANTE_ZEROED_HEAPS").is_ok_and(|v| v.trim() == "1"))
}

/// The bytes heaps kept alive may leave unused before buffers are committed again.
fn waste_limit() -> u64 {
    static LIMIT: OnceLock<u64> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        std::env::var("VIGILANTE_ZEROED_HEAPS_WASTE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(512) << 20
    })
}

/// The bytes of the heaps in use (the current one and the full ones some buffer still holds).
static ALIVE: AtomicU64 = AtomicU64::new(0);
/// The bytes of the buffers alive in them.
static LIVE: AtomicU64 = AtomicU64::new(0);
/// Buffers placed, committed for the waste, heaps made, heaps gone.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// A heap's account, shared by its buffers.
struct Entry {
    /// The bytes of its buffers alive.
    live: AtomicU64,
    /// Full: no buffer is placed in it again.
    full: AtomicBool,
    /// Counted out of [`ALIVE`], once.
    gone: AtomicBool,
}

impl Entry {
    /// Out of [`ALIVE`] once it is full and its last buffer has gone.
    fn look(&self) {
        if self.full.load(SeqCst) && self.live.load(SeqCst) == 0 && !self.gone.swap(true, SeqCst) {
            ALIVE.fetch_sub(HEAP, SeqCst);
            COUNT[3].fetch_add(1, SeqCst);
        }
    }
}

struct Current {
    heap: ID3D12Heap,
    entry: Arc<Entry>,
    /// Where the next buffer goes.
    at: u64,
}

impl Current {
    fn full(self) {
        self.entry.full.store(true, SeqCst);
        self.entry.look();
    }
}

#[derive(Default)]
struct State {
    current: Option<Current>,
    /// The next heap, made ahead.
    spare: Option<ID3D12Heap>,
    /// The thread makes a spare (set when one was taken, or one was made on a title thread).
    want_spare: bool,
    /// The thread was started.
    started: bool,
}

// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A zeroed heap of the card's memory for buffers (made with no lock held).
#[track_caller]
fn make(device: &ID3D12Device) -> Option<ID3D12Heap> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { device.CreateHeap(&desc, &mut heap) };
    match made.ok().and(heap) {
        Some(heap) => {
            crate::made::at("zeroed heap of title buffers", HEAP);
            crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
            crate::host::name(&heap, || "a zeroed heap of title buffers".into());
            COUNT[2].fetch_add(1, SeqCst);
            Some(heap)
        }
        None => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!("zeroed heaps: a heap could not be made: those buffers committed meanwhile (said once)"));
            None
        }
    }
}

/// The thread that keeps the next heap made ahead.
fn spare_thread() {
    loop {
        {
            let mut s = state();
            while s.as_ref().is_none_or(|s| !s.want_spare || s.spare.is_some()) {
                s = WAKE.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        }
        let Some(host) = crate::host::host() else { return };
        let made = make(&host.device);
        let mut s = state();
        let s = s.get_or_insert_with(State::default);
        s.want_spare = false;
        if s.spare.is_none() {
            s.spare = made;
        }
    }
}

/// The buffer's hold on its heap's piece ([`hold`]): its bytes leave the account when it goes.
pub(crate) struct Held {
    entry: Arc<Entry>,
    /// The buffer's heap, kept alive while the buffer is.
    _heap: ID3D12Heap,
    len: u64,
}

impl Drop for Held {
    fn drop(&mut self) {
        LIVE.fetch_sub(self.len, SeqCst);
        self.entry.live.fetch_sub(self.len, SeqCst);
        self.entry.look();
    }
}

/// A piece of zeroed memory for a buffer of `size` bytes: the heap, the byte it starts at,
/// and the hold to give the buffer made there ([`hold`]). `None`: commit it, as before (off,
/// too large, too much left unused, or no heap could be made).
#[track_caller]
pub(crate) fn take(device: &ID3D12Device, size: u64) -> Option<(ID3D12Heap, u64, Held)> {
    if !on() {
        return None;
    }
    let len = size.max(1).next_multiple_of(STEP);
    if len > MOST {
        return None;
    }
    let mut guard = state();
    loop {
        let s = guard.get_or_insert_with(State::default);
        if let Some(c) = s.current.as_mut()
            && c.at + len <= HEAP
        {
            let at = c.at;
            c.at += len;
            c.entry.live.fetch_add(len, SeqCst);
            LIVE.fetch_add(len, SeqCst);
            COUNT[0].fetch_add(1, SeqCst);
            return Some((c.heap.clone(), at, Held { entry: c.entry.clone(), _heap: c.heap.clone(), len }));
        }
        // A new heap: unless too much of those alive is left unused.
        let tail = s.current.as_ref().map_or(0, |c| HEAP - c.at);
        let waste = ALIVE.load(SeqCst).saturating_sub(LIVE.load(SeqCst)).saturating_sub(tail);
        if waste > waste_limit() {
            if COUNT[1].fetch_add(1, SeqCst) == 0 {
                tracing::info!(
                    waste_mb = waste >> 20,
                    limit_mb = waste_limit() >> 20,
                    "zeroed heaps: their unused bytes are past the limit: such buffers committed until heaps go \
                     (said once; VIGILANTE_ZEROED_HEAPS_WASTE_MB)"
                );
            }
            return None;
        }
        if !s.started {
            s.started = true;
            let _ = std::thread::Builder::new().name("larp-zeroed-heaps".into()).spawn(spare_thread);
        }
        let heap = match s.spare.take() {
            Some(heap) => heap,
            None => {
                drop(guard);
                let heap = {
                    make(device)
                }?;
                guard = state();
                let s = guard.get_or_insert_with(State::default);
                if s.current.as_ref().is_some_and(|c| c.at + len <= HEAP) {
                    // Another thread put a heap in meanwhile: this one is the spare.
                    if s.spare.is_none() {
                        s.spare = Some(heap);
                    }
                    continue;
                }
                heap
            }
        };
        let s = guard.get_or_insert_with(State::default);
        if let Some(full) = s.current.take() {
            full.full();
        }
        ALIVE.fetch_add(HEAP, SeqCst);
        s.current = Some(Current {
            heap,
            entry: Arc::new(Entry { live: AtomicU64::new(0), full: AtomicBool::new(false), gone: AtomicBool::new(false) }),
            at: 0,
        });
        s.want_spare = true;
        WAKE.notify_all();
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                heap_mb = HEAP >> 20,
                most_mb = MOST >> 20,
                "zeroed heaps: the card's copies of title memory and of buffer objects are placed in zeroed heaps \
                 of ours, not committed one by one (VIGILANTE_ZEROED_HEAPS=0: committed)"
            );
        });
    }
}

/// Gives `buffer` its hold on its piece: the heap lives, and the piece stays counted, until the
/// host destroys the buffer.
pub(crate) fn hold(buffer: &ID3D12Resource, held: Held) {
    let piece = Box::into_raw(Box::new(Piece { methods: &METHODS, refs: AtomicU32::new(1), _held: held }));
    // SAFETY: a COM object of ours, its first field its method table; the `IUnknown` made here
    // owns the reference it was made with.
    let unknown = unsafe { IUnknown::from_raw(piece.cast()) };
    // SAFETY: a plain call on a live buffer; the host takes a reference of its own and releases
    // it when it destroys the buffer.
    if unsafe { buffer.SetPrivateDataInterface(&KEY, &unknown) }.is_err() {
        // The heap must outlive the buffer: kept for good.
        std::mem::forget(unknown);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!("zeroed heaps: a buffer takes no private data: its heap is kept for good (said once)"));
    }
}

/// The counts for the memory lines: buffers placed, committed for the waste, heaps made, heaps
/// gone, and the bytes of heaps alive and of buffers alive in them.
#[allow(dead_code)]
pub(crate) fn counts() -> [u64; 6] {
    [
        COUNT[0].load(SeqCst),
        COUNT[1].load(SeqCst),
        COUNT[2].load(SeqCst),
        COUNT[3].load(SeqCst),
        ALIVE.load(SeqCst),
        LIVE.load(SeqCst),
    ]
}

/// A buffer's [`Held`], as private data: a minimal COM object (its first field the table of
/// `IUnknown`'s three methods).
#[repr(C)]
struct Piece {
    methods: &'static Methods,
    refs: AtomicU32,
    _held: Held,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Piece::query, add_ref: Piece::add_ref, release: Piece::release };

/// The key of a [`Piece`] in a buffer's private data.
const KEY: GUID = GUID::from_u128(0x3d6e_91a4_7f2c_4b08_a5e1_c27b_904f_6d1e);

impl Piece {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: the caller's pointers; `this` is a live `Piece`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Piece::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        unsafe { &*this.cast::<Piece>() }.refs.fetch_add(1, SeqCst) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        let left = unsafe { &*this.cast::<Piece>() }.refs.fetch_sub(1, SeqCst) - 1;
        if left == 0 {
            // SAFETY: the last reference: made by `Box::into_raw` in `hold`.
            drop(unsafe { Box::from_raw(this.cast::<Piece>()) });
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Places a burst like a movie start's (the card's copies of title memory, 320 KiB) in
    /// zeroed heaps, timed against committing them, and checks the accounts: every heap but
    /// the current one goes with its buffers. Needs the card. `-- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_burst_is_placed_and_its_heaps_go() {
        let host = crate::host::host().expect("a host device");
        let size = 320u64 << 10;
        let n = 2000;
        let t0 = std::time::Instant::now();
        let mut kept = Vec::new();
        for _ in 0..n {
            let (heap, at, held) = take(&host.device, size).expect("a piece");
            let buffer = host.owned_title_buffer(size, Some((&heap, at))).expect("placed");
            hold(&buffer, held);
            kept.push(buffer);
        }
        let placed = t0.elapsed();
        eprintln!("placed {n} of 320 KiB in zeroed heaps: {placed:?}, {:.1} us each; counts {:?}", placed.as_secs_f64() * 1e6 / n as f64, counts());
        let t1 = std::time::Instant::now();
        let committed: Vec<_> = (0..n).map(|_| host.owned_title_buffer(size, None).expect("committed")).collect();
        let took = t1.elapsed();
        eprintln!("committed {n}: {took:?}, {:.1} us each", took.as_secs_f64() * 1e6 / n as f64);
        drop(committed);
        assert_eq!(LIVE.load(SeqCst), n as u64 * size.next_multiple_of(STEP));
        drop(kept);
        assert_eq!(LIVE.load(SeqCst), 0);
        // Only the current heap is left alive.
        assert_eq!(ALIVE.load(SeqCst), HEAP);
        assert!(placed < took, "placing should be quicker than committing");
    }
}
