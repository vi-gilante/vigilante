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
        }
    }

    fn any(&self) -> bool {
        self.safezone.is_some()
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_x86::{Code, Decoder, DecoderOptions, Instruction, Mnemonic, Register};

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

}
