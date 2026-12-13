//! Opt-in ultrawide patches of the title's own code: the safe zone range, the loading art
//! fit, the full-screen prompt canvas and the camera's field of view scale.
//!
//! Each is an option (`VIGILANTE_SAFEZONE_MIN_X`/`_Y`, `VIGILANTE_LOADING_ART`,
//! `VIGILANTE_UW_PROMPT_FIX`, `VIGILANTE_FOV_SCALE`, or the settings file's keys) that is off
//! until asked for; with none set nothing here touches the image. Every patch is a plan of
//! edits, `(address, the bytes it expects, the bytes it writes)`, and a cave of code in a page
//! of ours within reach of the title's code. The plan is checked against the mapped retail
//! image first: one byte that differs and nothing of that option is written, and the log says
//! why it stood aside.
//!
//! The retail-build addresses and the title's structure offsets below were found by
//! VI-Ultrawide (outcome/VI-Ultrawide, MIT licence, Copyright (c) 2026 PicaroDL) and are used
//! here as facts about the title; the code in the caves is our own (it keeps the registers
//! and the flags the title's code may still need). See `THIRD-PARTY-NOTICES.md`.

use std::fmt::Write as _;

use anyhow::{Context, Result, ensure};

/// One edit of the title's image: where, the bytes it must have, the bytes to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub at: usize,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

/// A cave of code (and data) for the page of ours at the address the plan was built for, and
/// the edits that lead to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub cave: Vec<u8>,
    pub edits: Vec<Edit>,
}

/// What the options ask for, from the settings (`vg_hle::settings::requested_number`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Options {
    /// The safe zone minimum on each axis, the title's 0.93 for the axis not asked for.
    pub safezone: Option<(f32, f32)>,
    pub loading_fit: bool,
    pub prompt_fix: bool,
    pub fov_scale: Option<f32>,
}

/// The title's own lowest safe zone value, and the clamp of `UISafeZoneBox::SetSafeZone`.
pub(crate) const SAFEZONE_VANILLA_MIN: f32 = 0.93;
const SAFEZONE_VANILLA_CLAMP: f32 = 0.70;

impl Options {
    /// The options from a lookup of the numbers the settings gave (`None`: left at default).
    pub(crate) fn from_numbers(get: impl Fn(&str) -> Option<f64>) -> Options {
        let below_vanilla = |key: &str| get(key).map(|v| v as f32).filter(|v| v.is_finite() && (0.1..SAFEZONE_VANILLA_MIN - 1e-4).contains(v));
        let (x, y) = (below_vanilla("safezone_min_x"), below_vanilla("safezone_min_y"));
        Options {
            safezone: (x.is_some() || y.is_some()).then(|| (x.unwrap_or(SAFEZONE_VANILLA_MIN), y.unwrap_or(SAFEZONE_VANILLA_MIN))),
            loading_fit: get("loading_art") == Some(1.0),
            prompt_fix: get("uw_prompt_fix") == Some(1.0),
            fov_scale: get("fov_scale").map(|v| v as f32).filter(|v| v.is_finite() && (0.5..=2.0).contains(v) && (v - 1.0).abs() > 1e-4),
        }
    }

    fn any(&self) -> bool {
        self.safezone.is_some() || self.loading_fit || self.prompt_fix || self.fov_scale.is_some()
    }
}

/// A displacement from the end of an instruction (`next`) to `target`.
fn rel(target: usize, next: usize) -> Result<[u8; 4]> {
    let d = i32::try_from(target as i64 - next as i64).with_context(|| format!("{target:#x} is out of reach of {next:#x}"))?;
    Ok(d.to_le_bytes())
}

/// A small assembler for a cave at a known address: bytes, near jumps to labels or to the
/// title, data. Labels are the offsets from the cave's start.
struct Asm {
    at: usize,
    code: Vec<u8>,
    labels: Vec<(&'static str, usize)>,
    jumps: Vec<(usize, &'static str)>,
}

impl Asm {
    fn new(at: usize) -> Asm {
        Asm { at, code: Vec::new(), labels: Vec::new(), jumps: Vec::new() }
    }
    fn b(&mut self, bytes: &[u8]) -> &mut Asm {
        self.code.extend_from_slice(bytes);
        self
    }
    fn label(&mut self, name: &'static str) -> &mut Asm {
        self.labels.push((name, self.code.len()));
        self
    }
    /// `op` (a near conditional or unconditional jump's opcode) to a label of the cave.
    fn jump(&mut self, op: &[u8], to: &'static str) -> &mut Asm {
        self.code.extend_from_slice(op);
        self.jumps.push((self.code.len(), to));
        self.code.extend_from_slice(&[0; 4]);
        self
    }
    /// A `rel32` instruction's displacement slot to an address of the title or of this cave.
    fn to_address(&mut self, target: usize) -> Result<&mut Asm> {
        let next = self.at + self.code.len() + 4;
        self.code.extend_from_slice(&rel(target, next)?);
        Ok(self)
    }
    fn offset(&self, name: &str) -> usize {
        self.labels.iter().find(|l| l.0 == name).map(|l| l.1).expect("a label the cave defines")
    }
    fn finish(mut self) -> Result<Vec<u8>> {
        for (slot, to) in std::mem::take(&mut self.jumps) {
            let target = self.offset(to);
            let d = i32::try_from(target as i64 - (slot as i64 + 4))?;
            self.code[slot..slot + 4].copy_from_slice(&d.to_le_bytes());
        }
        Ok(self.code)
    }
}

// ---- 1. The safe zone range ----

/// The Safe Zone slider's lower bound, 0.93 as a float in the title's data (the `parMember`'s
/// minimum attribute).
const SAFEZONE_MIN_DATA: u32 = 0x06c5_91e4;
/// `vmovups [rsi+0x50], xmm0`: the slider stores `[min x, min y, max x, max y]`.
const SAFEZONE_SLIDER_STORE: u32 = 0x0239_8522;
const SAFEZONE_STORE_BYTES: [u8; 5] = [0xc5, 0xf8, 0x11, 0x46, 0x50];
/// `vucomiss xmm1, [0.70]` and `vucomiss xmm2, [0.70]` of `UISafeZoneBox::SetSafeZone`.
const SAFEZONE_CLAMP_X: u32 = 0x022c_2b57;
const SAFEZONE_CLAMP_Y: u32 = 0x022c_2b65;
const SAFEZONE_CLAMP_X_OP: [u8; 4] = [0xc5, 0xf8, 0x2e, 0x0d];
const SAFEZONE_CLAMP_Y_OP: [u8; 4] = [0xc5, 0xf8, 0x2e, 0x15];
/// The shared 0.70 in the read-only data.
const SAFEZONE_CLAMP_CONST: u32 = 0x0615_a200;
/// The cave's layout: the four bounds, the two clamps, then the code.
const SAFEZONE_CLAMP_AT: usize = 16;
const SAFEZONE_CODE_AT: usize = 24;

/// The safe zone range: the slider's bounds and the title's clamp lowered per axis. The data
/// minimum goes to the lower of the two (the title reads a saved value against it), the store
/// of the slider's bounds takes ours, and each clamp reads its own constant.
pub(crate) fn safezone_plan(base: usize, cave: usize, (min_x, min_y): (f32, f32)) -> Result<Plan> {
    let mut a = Asm::new(cave);
    for v in [min_x, min_y, 1.0, 1.0, min_x.min(SAFEZONE_VANILLA_CLAMP), min_y.min(SAFEZONE_VANILLA_CLAMP)] {
        a.b(&v.to_le_bytes());
    }
    ensure!(a.code.len() == SAFEZONE_CODE_AT, "safe zone cave data layout");
    a.b(&[0xc5, 0xf8, 0x10, 0x05]); // vmovups xmm0, [rip + bounds]
    a.to_address(cave)?;
    a.b(&SAFEZONE_STORE_BYTES); // vmovups [rsi+0x50], xmm0: the title's own store, of our bounds
    a.b(&[0xe9]);
    a.to_address(base + SAFEZONE_SLIDER_STORE as usize + 5)?;
    let code = a.finish()?;

    let clamp = |rva: u32, op: [u8; 4], to: usize| -> Result<Edit> {
        let at = base + rva as usize;
        let (old, new) = (rel(base + SAFEZONE_CLAMP_CONST as usize, at + 8)?, rel(cave + to, at + 8)?);
        Ok(Edit { at, old: [op.as_slice(), &old].concat(), new: [op.as_slice(), &new].concat() })
    };
    let store = base + SAFEZONE_SLIDER_STORE as usize;
    let jump = [&[0xe9][..], &rel(cave + SAFEZONE_CODE_AT, store + 5)?].concat();
    Ok(Plan {
        cave: code,
        edits: vec![
            Edit {
                at: base + SAFEZONE_MIN_DATA as usize,
                old: SAFEZONE_VANILLA_MIN.to_le_bytes().to_vec(),
                new: min_x.min(min_y).to_le_bytes().to_vec(),
            },
            Edit { at: store, old: SAFEZONE_STORE_BYTES.to_vec(), new: jump },
            clamp(SAFEZONE_CLAMP_X, SAFEZONE_CLAMP_X_OP, SAFEZONE_CLAMP_AT)?,
            clamp(SAFEZONE_CLAMP_Y, SAFEZONE_CLAMP_Y_OP, SAFEZONE_CLAMP_AT + 4)?,
        ],
    })
}

// ---- 2. The loading art ----

/// The entry of Scaleform's `MovieImpl` view update (rcx the movie): `push rsi; push rdi;
/// push rbp; push rbx; sub rsp, 0xc8`.
const VIEW_UPDATE: u32 = 0x013c_c090;
const VIEW_ENTRY: [u8; 11] = [0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xc8, 0x00, 0x00, 0x00];
/// `mov eax, [rsi+0xf0]` in the same function: the movie's scale mode, a jump table over 0 to 3 next.
const SCALE_MODE_READ: u32 = 0x013c_c16f;
const SCALE_MODE_BYTES: [u8; 6] = [0x8b, 0x86, 0xf0, 0x00, 0x00, 0x00];

/// The loading screens are movies of scale mode 3 (NoBorder), which zooms the 16:9 stage until
/// it covers the viewport: on a wider screen the art loses its top and bottom. Taking mode 3
/// as mode 1 (ShowAll) shows the whole stage, centred; the art's layers reach past the stage,
/// so the movie also gets a scissor rectangle of the 16:9 stage, which the title's update
/// applies when the flag 4 of the viewport is set. The movie's viewport is at `+0xa8`: left,
/// top, width and height at `+0xb0` to `+0xbc`, the scissor at `+0xc0` to `+0xcc`, flags `+0xd0`.
pub(crate) fn loading_art_plan(base: usize, cave: usize) -> Result<Plan> {
    let mut a = Asm::new(cave);
    a.b(&[0x83, 0xb9, 0xf0, 0x00, 0x00, 0x00, 0x03]) // cmp dword [rcx+0xf0], 3
        .jump(&[0x0f, 0x85], "out") // jne out: not NoBorder
        .b(&[0x50, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52]) // push rax, rdx, r8, r9, r10
        .b(&[0x8b, 0x81, 0xbc, 0x00, 0x00, 0x00]) // mov eax, [rcx+0xbc]: the height
        .b(&[0x6b, 0xc0, 0x10, 0x99]) // imul eax, eax, 16; cdq
        .b(&[0x41, 0xb8, 0x09, 0x00, 0x00, 0x00, 0x41, 0xf7, 0xf8]) // mov r8d, 9; idiv r8d: the stage's width
        .b(&[0x44, 0x8b, 0x89, 0xb8, 0x00, 0x00, 0x00]) // mov r9d, [rcx+0xb8]: the width
        .b(&[0x44, 0x39, 0xc8]) // cmp eax, r9d
        .jump(&[0x0f, 0x8d], "restore") // jge restore: no wider than 16:9
        .b(&[0x41, 0x29, 0xc1, 0x41, 0xd1, 0xf9]) // sub r9d, eax; sar r9d, 1
        .b(&[0x44, 0x03, 0x89, 0xb0, 0x00, 0x00, 0x00]) // add r9d, [rcx+0xb0]: left + (width - stage) / 2
        .b(&[0x44, 0x89, 0x89, 0xc0, 0x00, 0x00, 0x00]) // mov [rcx+0xc0], r9d: scissor left
        .b(&[0x44, 0x8b, 0x91, 0xb4, 0x00, 0x00, 0x00]) // mov r10d, [rcx+0xb4]
        .b(&[0x44, 0x89, 0x91, 0xc4, 0x00, 0x00, 0x00]) // mov [rcx+0xc4], r10d: scissor top
        .b(&[0x89, 0x81, 0xc8, 0x00, 0x00, 0x00]) // mov [rcx+0xc8], eax: scissor width
        .b(&[0x44, 0x8b, 0x91, 0xbc, 0x00, 0x00, 0x00]) // mov r10d, [rcx+0xbc]
        .b(&[0x44, 0x89, 0x91, 0xcc, 0x00, 0x00, 0x00]) // mov [rcx+0xcc], r10d: scissor height
        .b(&[0x83, 0x89, 0xd0, 0x00, 0x00, 0x00, 0x04]) // or dword [rcx+0xd0], 4: use the scissor
        .label("restore")
        .b(&[0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x58]) // pop r10, r9, r8, rdx, rax
        .label("out")
        .b(&VIEW_ENTRY) // the instructions the jump displaced
        .b(&[0xe9]);
    a.to_address(base + VIEW_UPDATE as usize + VIEW_ENTRY.len())?;
    a.label("mode")
        .b(&[0x9c]) // pushfq
        .b(&SCALE_MODE_BYTES) // mov eax, [rsi+0xf0]
        .b(&[0x83, 0xf8, 0x03, 0x75, 0x05, 0xb8, 0x01, 0x00, 0x00, 0x00]) // cmp eax, 3; jne +5; mov eax, 1
        .b(&[0x9d, 0xe9]); // popfq; jmp
    a.to_address(base + SCALE_MODE_READ as usize + SCALE_MODE_BYTES.len())?;
    let mode = a.offset("mode");
    let code = a.finish()?;

    let (entry, read) = (base + VIEW_UPDATE as usize, base + SCALE_MODE_READ as usize);
    let jump = |from: usize, to: usize, len: usize| -> Result<Vec<u8>> {
        let mut j = vec![0xe9];
        j.extend_from_slice(&rel(to, from + 5)?);
        j.resize(len, 0x90);
        Ok(j)
    };
    Ok(Plan {
        cave: code,
        edits: vec![
            Edit { at: entry, old: VIEW_ENTRY.to_vec(), new: jump(entry, cave, VIEW_ENTRY.len())? },
            Edit { at: read, old: SCALE_MODE_BYTES.to_vec(), new: jump(read, cave + mode, SCALE_MODE_BYTES.len())? },
        ],
    })
}

// ---- 3. The full-screen prompt canvas ----

/// Where the title's layout asks a canvas for its design size (rbx its owner, rdi the
/// viewport size, rcx the canvas): `call DESIGN_GETTER`.
const PROMPT_HOOK: u32 = 0x012a_5002;
const DESIGN_GETTER: u32 = 0x007b_cd50;

/// "LOAD SAVED GAME?" and its like are full-screen canvases of 3840x2160 set to stretch, drawn
/// stretched on a wider screen. Before the title fetches the design size of such a canvas, the
/// design's width goes up to the viewport's aspect, so the stretch is uniform and the band
/// still spans the screen. Any other fit mode, design size, or a screen no wider than 16:9 is
/// left as it was. Only volatile registers the callee does not take (r11, xmm5) are used, and
/// the cave ends in a jump to the getter, which returns to the call's caller.
pub(crate) fn prompt_plan(base: usize, cave: usize) -> Result<Plan> {
    let mut a = Asm::new(cave);
    let pair = u64::from(3840.0f32.to_bits()) | u64::from(2160.0f32.to_bits()) << 32;
    a.b(&[0x4c, 0x8b, 0x9b, 0xe8, 0x00, 0x00, 0x00, 0x4d, 0x85, 0xdb]) // mov r11, [rbx+0xe8]; test r11, r11
        .jump(&[0x0f, 0x84], "out")
        .b(&[0x41, 0x83, 0x7b, 0x1c, 0x01]) // cmp dword [r11+0x1c], 1: stretch
        .jump(&[0x0f, 0x85], "out")
        .b(&[0x80, 0xb9, 0x55, 0x01, 0x00, 0x00, 0x00]) // cmp byte [rcx+0x155], 0
        .jump(&[0x0f, 0x84], "out")
        .b(&[0x49, 0xbb]) // mov r11, (3840.0, 2160.0)
        .b(&pair.to_le_bytes())
        .b(&[0x4c, 0x39, 0x99, 0x98, 0x00, 0x00, 0x00]) // cmp [rcx+0x98], r11: the design size
        .jump(&[0x0f, 0x85], "out")
        .b(&[0x83, 0x7f, 0x04, 0x00]) // cmp dword [rdi+4], 0: a viewport height
        .jump(&[0x0f, 0x84], "out")
        .b(&[0xc5, 0xfa, 0x10, 0xa9, 0x9c, 0x00, 0x00, 0x00]) // vmovss xmm5, [rcx+0x9c]: design height
        .b(&[0xc5, 0xd2, 0x59, 0x2f]) // vmulss xmm5, xmm5, [rdi]: * viewport width
        .b(&[0xc5, 0xd2, 0x5e, 0x6f, 0x04]) // vdivss xmm5, xmm5, [rdi+4]: / viewport height
        .b(&[0xc5, 0xd2, 0x5f, 0xa9, 0x98, 0x00, 0x00, 0x00]) // vmaxss xmm5, xmm5, [rcx+0x98]
        .b(&[0xc5, 0xfa, 0x11, 0xa9, 0x98, 0x00, 0x00, 0x00]) // vmovss [rcx+0x98], xmm5: design width
        .label("out")
        .b(&[0xe9]);
    a.to_address(base + DESIGN_GETTER as usize)?;
    let code = a.finish()?;
    let site = base + PROMPT_HOOK as usize;
    let call = |to: usize| -> Result<Vec<u8>> { Ok([&[0xe8][..], &rel(to, site + 5)?].concat()) };
    Ok(Plan {
        cave: code,
        edits: vec![Edit { at: site, old: call(base + DESIGN_GETTER as usize)?, new: call(cave)? }],
    })
}

// ---- 4. The field of view scale ----

/// `vucomiss xmm7, [rip + disp32]` on the camera's field of view, eight bytes.
const FOV_HOOK: u32 = 0x0416_324c;
const FOV_OP: [u8; 4] = [0xc5, 0xf8, 0x2e, 0x3d];

/// The field of view scale: the value in xmm7 is multiplied before the title compares it. `current` is the
/// eight bytes found at the site (the operand's displacement is the title's, any value).
pub(crate) fn fov_plan(base: usize, cave: usize, scale: f32, current: &[u8; 8]) -> Result<Plan> {
    ensure!(current[..4] == FOV_OP, "the camera's compare is not the instruction this patch is for");
    let site = base + FOV_HOOK as usize;
    let disp = i32::from_le_bytes([current[4], current[5], current[6], current[7]]);
    let target = usize::try_from(site as i64 + 8 + i64::from(disp))?;
    let mut a = Asm::new(cave);
    a.b(&scale.to_le_bytes());
    a.b(&[0xc5, 0xc2, 0x59, 0x3d]); // vmulss xmm7, xmm7, [rip + scale]
    a.to_address(cave)?;
    a.b(&FOV_OP); // vucomiss xmm7, [the title's operand]
    a.to_address(target)?;
    a.b(&[0xe9]);
    a.to_address(site + 8)?;
    let code = a.finish()?;
    let mut jump = vec![0xe9];
    jump.extend_from_slice(&rel(cave + 4, site + 5)?);
    jump.extend_from_slice(&[0x90; 3]);
    Ok(Plan { cave: code, edits: vec![Edit { at: site, old: current.to_vec(), new: jump }] })
}

// ---- Applying a plan ----

/// The first edit's bytes that differ from the image, as a line for the log.
fn mismatch(plan: &Plan, base: usize, read: &dyn Fn(usize, usize) -> Vec<u8>) -> Option<String> {
    plan.edits.iter().find_map(|e| {
        let found = read(e.at, e.old.len());
        (found != e.old).then(|| {
            let mut s = format!("title+{:#x} has ", e.at - base);
            for b in &found {
                let _ = write!(s, "{b:02x}");
            }
            let _ = write!(s, ", not ");
            for b in &e.old {
                let _ = write!(s, "{b:02x}");
            }
            s
        })
    })
}

/// Checks `plan_for(cave)` against the image, then puts the cave in a page of ours and the
/// edits in the image. Nothing is written when any expected byte differs.
///
/// # Safety
/// `base` is the mapped retail image and no title thread runs yet.
unsafe fn apply(base: usize, plan_for: &dyn Fn(usize) -> Result<Plan>) -> std::result::Result<(), String> {
    // SAFETY: mapped image at `base` (the caller); only the bytes of the edits are read.
    let read = |at: usize, len: usize| unsafe { std::slice::from_raw_parts(at as *const u8, len).to_vec() };
    // A first plan at an address inside the image: only what it expects is read.
    let probe = plan_for(base).map_err(|e| e.to_string())?;
    if let Some(why) = mismatch(&probe, base, &read) {
        return Err(why);
    }
    let size = probe.cave.len();
    let cave = vg_loader::cave_alloc(base, size).map_err(|e| e.to_string())?;
    let plan = plan_for(cave).map_err(|e| e.to_string())?;
    // SAFETY: our own page, fresh; the title's threads have not started.
    unsafe { vg_loader::cave_fill(cave, &plan.cave) }.map_err(|e| e.to_string())?;
    for e in &plan.edits {
        // SAFETY: mapped code or data of the image, compared above and again by `patch`.
        unsafe { vg_loader::patch(e.at, &e.old, &e.new) }.map_err(|e| format!("a write failed after the check: {e}"))?;
    }
    Ok(())
}

fn report(name: &str, what: std::result::Result<(), String>, active: &str) {
    match what {
        Ok(()) => {
            tracing::info!("ultrawide: {name}: {active}");
            println!("ultrawide      {name}: {active}");
        }
        Err(why) => {
            tracing::warn!("ultrawide: {name} stands aside, nothing of it is written: {why}");
            println!("ultrawide      {name} stands aside, the title is as it was: {why}");
        }
    }
}

/// Installs the options asked for in the image at `base`, if it is the retail build. Call
/// after the settings are loaded and before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    install_options(blake3_hex, base, Options::from_numbers(vg_hle::settings::requested_number));
}

fn install_options(blake3_hex: &str, base: usize, o: Options) {
    if !o.any() {
        return;
    }
    if blake3_hex != crate::hooks::RETAIL_BUILD {
        let why = "this is not the retail build the addresses are of";
        tracing::warn!("ultrawide: the options asked for stand aside: {why}");
        println!("ultrawide      the options asked for stand aside, the title is as it was: {why}");
        return;
    }
    if let Some((x, y)) = o.safezone {
        // SAFETY: the retail image mapped at `base`, before the title's threads (the caller).
        let r = unsafe { apply(base, &|cave| safezone_plan(base, cave, (x, y))) };
        report("safe zone range", r, &format!("the slider and the clamp go down to {x} sideways, {y} vertically"));
    }
    if o.loading_fit {
        // SAFETY: as above.
        let r = unsafe { apply(base, &|cave| loading_art_plan(base, cave)) };
        report("loading art", r, "fit, the whole 16:9 picture centred");
    }
    if o.prompt_fix {
        // SAFETY: as above.
        let r = unsafe { apply(base, &|cave| prompt_plan(base, cave)) };
        report("full-screen prompts", r, "drawn at the screen's aspect");
    }
    if let Some(scale) = o.fov_scale {
        // SAFETY: as above.
        let current = unsafe { ((base + FOV_HOOK as usize) as *const [u8; 8]).read_unaligned() };
        // SAFETY: as above.
        let r = unsafe { apply(base, &|cave| fov_plan(base, cave, scale, &current)) };
        report("field of view scale", r, &format!("the camera's field of view times {scale}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_x86::{Code, Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};

    const BASE: usize = 0x1_4000_0000;
    const CAVE: usize = 0x1_3000_0000;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// The instructions of `code[from..]` as the processor reads them from address `CAVE + from`;
    /// every byte is part of one.
    fn decode(code: &[u8], from: usize) -> Vec<Instruction> {
        let mut decoder = Decoder::with_ip(64, &code[from..], (CAVE + from) as u64, DecoderOptions::NONE);
        let mut out = Vec::new();
        while decoder.can_decode() {
            let i = decoder.decode();
            assert!(!i.is_invalid(), "an instruction does not decode at {:#x}", i.ip());
            out.push(i);
        }
        out
    }

    /// What a plan changes, applied to a copy of the bytes it expects: every edit's old bytes are
    /// found where it says, and no two edits (nor an edit and the cave) share a byte.
    fn applied(plan: &Plan) -> Vec<(usize, Vec<u8>)> {
        let mut spans: Vec<(usize, usize)> = plan.edits.iter().map(|e| (e.at, e.at + e.old.len())).collect();
        spans.sort_unstable();
        for pair in spans.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "two edits share a byte");
        }
        plan.edits
            .iter()
            .map(|e| {
                assert_eq!(e.old.len(), e.new.len(), "an edit changes the length of the code");
                (e.at, e.new.clone())
            })
            .collect()
    }

    #[test]
    fn nothing_asked_for_nothing_planned() {
        assert_eq!(Options::from_numbers(|_| None), Options::default());
        assert!(!Options::default().any());
        // Values that are the title's own, or out of range, leave the option at default.
        let o = Options::from_numbers(|k| match k {
            "safezone_min_x" | "safezone_min_y" => Some(0.93),
            "loading_art" | "uw_prompt_fix" => Some(0.0),
            "fov_scale" => Some(1.0),
            _ => None,
        });
        assert!(!o.any());
        let o = Options::from_numbers(|k| match k {
            "safezone_min_x" => Some(0.05),
            "safezone_min_y" => Some(f64::NAN),
            "fov_scale" => Some(3.0),
            _ => None,
        });
        assert!(!o.any());
    }

    #[test]
    fn a_mismatch_names_the_first_edit_that_differs() {
        let plan = safezone_plan(BASE, CAVE, (0.5, 0.93)).unwrap();
        let image = |plan: &Plan, flip: Option<usize>| {
            let plan = plan.clone();
            move |at: usize, len: usize| -> Vec<u8> {
                let e = plan.edits.iter().find(|e| e.at == at && e.old.len() == len).expect("an edit's bytes are asked for");
                let mut bytes = e.old.clone();
                if Some(at) == flip {
                    bytes[0] ^= 0xff;
                }
                bytes
            }
        };
        assert_eq!(mismatch(&plan, BASE, &image(&plan, None)), None);
        let at = plan.edits[2].at;
        let why = mismatch(&plan, BASE, &image(&plan, Some(at))).expect("one byte differs");
        assert!(why.starts_with(&format!("title+{:#x} has ", at - BASE)), "{why}");
    }

    #[test]
    fn options_come_from_the_numbers_the_settings_gave() {
        let o = Options::from_numbers(|k| match k {
            "safezone_min_x" => Some(0.5),
            "loading_art" => Some(1.0),
            "uw_prompt_fix" => Some(1.0),
            "fov_scale" => Some(1.25),
            _ => None,
        });
        assert_eq!(o.safezone, Some((0.5, SAFEZONE_VANILLA_MIN)));
        assert!(o.loading_fit && o.prompt_fix);
        assert_eq!(o.fov_scale, Some(1.25));
        let y = Options::from_numbers(|k| (k == "safezone_min_y").then_some(0.6));
        assert_eq!(y.safezone, Some((SAFEZONE_VANILLA_MIN, 0.6)));
    }

    // ---- the safe zone ----

    #[test]
    fn safezone_expects_the_bytes_the_title_has() {
        let plan = safezone_plan(BASE, CAVE, (0.5, 0.93)).unwrap();
        assert_eq!(plan.edits.len(), 4);
        // 0.93 as a float; the slider's store; the two compares of the clamp with their
        // displacements to the shared 0.70 (found at 0x0615a200).
        assert_eq!(plan.edits[0], Edit { at: BASE + 0x06c5_91e4, old: hex("7b146e3f"), new: 0.5f32.to_le_bytes().to_vec() });
        assert_eq!(plan.edits[1].at, BASE + 0x0239_8522);
        assert_eq!(plan.edits[1].old, hex("c5f8114650"));
        assert_eq!(plan.edits[2].at, BASE + 0x022c_2b57);
        assert_eq!(plan.edits[2].old, hex("c5f82e0da176e903"));
        assert_eq!(plan.edits[3].at, BASE + 0x022c_2b65);
        assert_eq!(plan.edits[3].old, hex("c5f82e159376e903"));
        applied(&plan);
    }

    #[test]
    fn safezone_cave_holds_the_bounds_and_stores_them_where_the_title_did() {
        let plan = safezone_plan(BASE, CAVE, (0.5, 0.4)).unwrap();
        let floats: Vec<f32> = plan.cave[..SAFEZONE_CODE_AT].chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        // The bounds, then the clamps: the title's 0.70 or less.
        assert_eq!(floats, [0.5, 0.4, 1.0, 1.0, 0.5, 0.4]);
        let code = decode(&plan.cave, SAFEZONE_CODE_AT);
        assert_eq!(code.len(), 3);
        assert_eq!((code[0].mnemonic(), code[1].mnemonic(), code[2].mnemonic()), (Mnemonic::Vmovups, Mnemonic::Vmovups, Mnemonic::Jmp));
        assert!(code[0].is_ip_rel_memory_operand() && code[0].ip_rel_memory_address() == CAVE as u64);
        assert_eq!(code[1].memory_base(), Register::RSI);
        assert_eq!(code[1].memory_displacement64(), 0x50);
        assert_eq!(code[1].op1_register(), Register::XMM0);
        assert_eq!(code[2].near_branch_target(), (BASE + 0x0239_8522 + 5) as u64);
        // The store's site jumps to the code, and the compares read the clamps.
        let jump = decode_at(&plan.edits[1].new, BASE + 0x0239_8522);
        assert_eq!(jump.near_branch_target(), (CAVE + SAFEZONE_CODE_AT) as u64);
        for (edit, at) in [(&plan.edits[2], CAVE + 16), (&plan.edits[3], CAVE + 20)] {
            let i = decode_at(&edit.new, edit.at);
            assert_eq!(i.code(), Code::VEX_Vucomiss_xmm_xmmm32);
            assert_eq!(i.ip_rel_memory_address(), at as u64);
            assert_eq!(i.len(), 8);
        }
    }

    fn decode_at(bytes: &[u8], ip: usize) -> Instruction {
        let mut decoder = Decoder::with_ip(64, bytes, ip as u64, DecoderOptions::NONE);
        let i = decoder.decode();
        assert!(!i.is_invalid());
        i
    }

    #[test]
    fn safezone_clamp_never_rises_above_the_titles_and_the_data_minimum_is_the_lower_axis() {
        let plan = safezone_plan(BASE, CAVE, (0.85, 0.93)).unwrap();
        let floats: Vec<f32> = plan.cave[..SAFEZONE_CODE_AT].chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(floats[4..], [SAFEZONE_VANILLA_CLAMP, SAFEZONE_VANILLA_CLAMP]);
        assert_eq!(plan.edits[0].new, 0.85f32.to_le_bytes());
        let both = safezone_plan(BASE, CAVE, (0.5, 0.25)).unwrap();
        assert_eq!(both.edits[0].new, 0.25f32.to_le_bytes());
    }

    #[test]
    fn safezone_is_out_of_reach_of_a_far_cave_and_says_so() {
        assert!(safezone_plan(BASE, BASE + (4 << 30), (0.5, 0.5)).is_err());
    }

    // ---- the loading art ----

    #[test]
    fn loading_art_expects_the_bytes_the_title_has() {
        let plan = loading_art_plan(BASE, CAVE).unwrap();
        assert_eq!(plan.edits.len(), 2);
        assert_eq!(plan.edits[0].at, BASE + 0x013c_c090);
        assert_eq!(plan.edits[0].old, hex("565755534881ecc8000000"));
        assert_eq!(plan.edits[1].at, BASE + 0x013c_c16f);
        assert_eq!(plan.edits[1].old, hex("8b86f0000000"));
        applied(&plan);
    }

    #[test]
    fn loading_art_cave_is_whole_instructions_and_keeps_the_registers_it_uses() {
        let plan = loading_art_plan(BASE, CAVE).unwrap();
        let code = decode(&plan.cave, 0);
        let m: Vec<Mnemonic> = code.iter().map(Instruction::mnemonic).collect();
        let pushes = m.iter().filter(|&&m| m == Mnemonic::Push).count();
        let pops = m.iter().filter(|&&m| m == Mnemonic::Pop).count();
        // The five volatile registers it computes in are given back on the one path that takes them.
        assert_eq!((pushes, pops), (5 + 4, 5), "five saved, the displaced entry's four pushes");
        assert!(m.contains(&Mnemonic::Idiv) && m.contains(&Mnemonic::Pushfq) && m.contains(&Mnemonic::Popfq));
        // Every jump goes into the cave or to the instruction after the displaced bytes.
        let (start, end) = (CAVE as u64, (CAVE + plan.cave.len()) as u64);
        for i in code.iter().filter(|i| i.near_branch_target() != 0) {
            let t = i.near_branch_target();
            let inside = (start..end).contains(&t);
            assert!(inside || t == (BASE + 0x013c_c090 + 11) as u64 || t == (BASE + 0x013c_c16f + 6) as u64, "{t:#x}");
        }
        // The two sites jump to the cave's two entries and fill what is left with no-ops.
        let (entry, mode) = (&plan.edits[0], &plan.edits[1]);
        assert_eq!(entry.new.len(), 11);
        assert_eq!(decode_at(&entry.new, entry.at).near_branch_target(), CAVE as u64);
        assert!(entry.new[5..].iter().all(|&b| b == 0x90));
        let to_mode = decode_at(&mode.new, mode.at).near_branch_target() as usize;
        assert!(to_mode > CAVE && to_mode < CAVE + plan.cave.len());
        assert_eq!(mode.new[5], 0x90);
        // The mode entry reads the scale mode, takes 3 as 1, and jumps back after the read.
        let tail = decode(&plan.cave, to_mode - CAVE);
        assert_eq!(
            tail.iter().map(Instruction::mnemonic).collect::<Vec<_>>(),
            [Mnemonic::Pushfq, Mnemonic::Mov, Mnemonic::Cmp, Mnemonic::Jne, Mnemonic::Mov, Mnemonic::Popfq, Mnemonic::Jmp]
        );
        assert_eq!(tail.last().unwrap().near_branch_target(), (BASE + 0x013c_c16f + 6) as u64);
        assert_eq!(tail[2].immediate(1), 3);
        assert_eq!(tail[4].immediate(1), 1);
    }

    #[test]
    fn loading_art_scissor_is_the_16_by_9_stage_centred() {
        // The stage's width is the height * 16 / 9; the scissor's left is the viewport's left plus
        // half of what is left over; its flag 4 is set last.
        let plan = loading_art_plan(BASE, CAVE).unwrap();
        let stores: Vec<(i64, Register)> = decode(&plan.cave, 0)
            .iter()
            .filter(|i| i.mnemonic() == Mnemonic::Mov && i.op0_kind() == OpKind::Memory && i.memory_base() == Register::RCX)
            .map(|i| (i.memory_displacement64() as i64, i.op1_register()))
            .collect();
        assert_eq!(stores, [(0xc0, Register::R9D), (0xc4, Register::R10D), (0xc8, Register::EAX), (0xcc, Register::R10D)]);
        let last_or = decode(&plan.cave, 0).into_iter().find(|i| i.mnemonic() == Mnemonic::Or).unwrap();
        assert_eq!((last_or.memory_displacement64(), last_or.immediate(1)), (0xd0, 4));
    }

    // ---- the prompt canvas ----

    #[test]
    fn prompt_expects_the_call_the_title_has() {
        let plan = prompt_plan(BASE, CAVE).unwrap();
        assert_eq!(plan.edits.len(), 1);
        assert_eq!(plan.edits[0].at, BASE + 0x012a_5002);
        assert_eq!(plan.edits[0].old, hex("e8497d51ff"));
        let call = decode_at(&plan.edits[0].new, plan.edits[0].at);
        assert_eq!((call.mnemonic(), call.near_branch_target()), (Mnemonic::Call, CAVE as u64));
        applied(&plan);
    }

    #[test]
    fn prompt_cave_ends_in_the_getter_and_writes_only_registers_the_callee_does_not_take() {
        let plan = prompt_plan(BASE, CAVE).unwrap();
        let code = decode(&plan.cave, 0);
        let last = code.last().unwrap();
        assert_eq!((last.mnemonic(), last.near_branch_target()), (Mnemonic::Jmp, (BASE + 0x007b_cd50) as u64));
        for i in &code {
            if i.op0_kind() == OpKind::Register && !matches!(i.mnemonic(), Mnemonic::Cmp | Mnemonic::Test) {
                assert!(matches!(i.op0_register(), Register::R11 | Register::XMM5), "{:?} writes {:?}", i.mnemonic(), i.op0_register());
            }
            if i.near_branch_target() != 0 && i.mnemonic() != Mnemonic::Jmp {
                // The early outs go to the jump at the end.
                assert_eq!(i.near_branch_target(), last.ip());
            }
        }
        // The design size it expects: 3840 x 2160 as two floats in one quadword.
        let imm = code.iter().find(|i| i.mnemonic() == Mnemonic::Mov && i.op1_kind() == OpKind::Immediate64).unwrap();
        assert_eq!(imm.immediate64(), u64::from(3840.0f32.to_bits()) | u64::from(2160.0f32.to_bits()) << 32);
        let widened: Vec<Mnemonic> = code.iter().map(Instruction::mnemonic).filter(|m| matches!(m, Mnemonic::Vmulss | Mnemonic::Vdivss | Mnemonic::Vmaxss)).collect();
        assert_eq!(widened, [Mnemonic::Vmulss, Mnemonic::Vdivss, Mnemonic::Vmaxss]);
    }

    // ---- the field of view ----

    #[test]
    fn fov_scale_multiplies_before_the_title_compares() {
        let current: [u8; 8] = hex("c5f82e3d56341200").try_into().unwrap();
        let plan = fov_plan(BASE, CAVE, 1.25, &current).unwrap();
        let site = BASE + 0x0416_324c;
        assert_eq!(plan.edits, vec![Edit { at: site, old: current.to_vec(), new: [hex("e9"), rel(CAVE + 4, site + 5).unwrap().to_vec(), vec![0x90; 3]].concat() }]);
        assert_eq!(f32::from_le_bytes(plan.cave[..4].try_into().unwrap()), 1.25);
        let code = decode(&plan.cave, 4);
        assert_eq!(code.iter().map(Instruction::mnemonic).collect::<Vec<_>>(), [Mnemonic::Vmulss, Mnemonic::Vucomiss, Mnemonic::Jmp]);
        assert_eq!(code[0].ip_rel_memory_address(), CAVE as u64);
        assert_eq!(code[0].op0_register(), Register::XMM7);
        // The compare keeps the title's operand (its displacement from the site), and the jump
        // lands after the eight displaced bytes.
        assert_eq!(code[1].ip_rel_memory_address(), (site as i64 + 8 + 0x123456) as u64);
        assert_eq!(code[1].op0_register(), Register::XMM7);
        assert_eq!(code[2].near_branch_target(), (site + 8) as u64);
        applied(&plan);
    }

    #[test]
    fn fov_scale_refuses_other_code() {
        let other: [u8; 8] = hex("c5f82e0d56341200").try_into().unwrap();
        assert!(fov_plan(BASE, CAVE, 1.25, &other).is_err());
    }
}
