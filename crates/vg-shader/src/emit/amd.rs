//! What the translator does differently on an AMD card. Every default here is off on any other
//! card: with [`set_host_amd`] never called with `true`, the translation is the one made without
//! this module.
//!
//! Ported from `iceboerg00/larp-amd` (GPL-3.0-or-later, as this repository), tag 4.6 at
//! `122dec1`, which builds on gamingwithhomie/larp, MrEikka/jaxe, Darner and VIctory-Belobug-AMD;
//! the reports and measurements named below are theirs. None of it has been run on an AMD card
//! by this project.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static HOST_IS_AMD: AtomicBool = AtomicBool::new(false);
static HOST_RDNA2: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// For tests on this thread: [`host_is_amd`] as given, whatever [`set_host_amd`] said.
    pub(super) static TEST_HOST_AMD: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Tells the translator whether the host GPU is AMD (`VendorId == 0x1002`).
pub fn set_host_amd(on: bool) {
    HOST_IS_AMD.store(on, Relaxed);
}

/// Tells the translator whether the host GPU gets the RX 6000 (RDNA 2) workarounds.
pub fn set_host_rdna2(on: bool) {
    HOST_RDNA2.store(on, Relaxed);
}

/// Whether [`set_host_amd`] said the host GPU is AMD.
pub fn host_is_amd() -> bool {
    #[cfg(test)]
    if let Some(amd) = TEST_HOST_AMD.get() {
        return amd;
    }
    HOST_IS_AMD.load(Relaxed)
}

fn switch(name: &str, default: bool) -> bool {
    match std::env::var(name).ok().as_deref().map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => default,
    }
}

/// Whether the atomics of the structure builder's programs get a UAV memory fence before them
/// (VIctory-Belobug-AMD `72e748ea`, Darner `builder_fences`): on AMD; `VIGILANTE_BVH_FENCES=0|1`.
pub fn bvh_fences() -> bool {
    switch("VIGILANTE_BVH_FENCES", host_is_amd())
}

/// Whether a pixel program's heap index that is not marked non-uniform is read as one value for
/// the wave (`WaveReadLaneFirst`) before its handle is made: on AMD; `VIGILANTE_HEAP_FIRST_LANE=0|1`.
///
/// AMD's Windows driver made a wrong address from `createHandleFromHeap` with an index loaded
/// per lane inside a pixel program's divergent code: a page fault and a lost device seconds into
/// the world (an RX 6750 XT; the same on an RX 7900 XTX and RX 7800 XT, larp-amd issue 247). An
/// index without the mark is the same in every lane by D3D12's rules, so no result changes.
pub fn heap_first_lane() -> bool {
    switch("VIGILANTE_HEAP_FIRST_LANE", host_is_amd())
}

/// The compute program whose lanes hold different heap indices without the non-uniform mark
/// (first cutscene and damage effects lose the device on RDNA 2, larp-amd issue 13).
const RDNA2_NONUNIFORM: &[u64] = &[0x3e28_ebd6_128b_d351];

/// The programs whose every non-constant heap index is marked non-uniform, by hash.
/// `VIGILANTE_HEAP_NONUNIFORM`: unset or `default`, [`RDNA2_NONUNIFORM`] on RDNA 2 and none elsewhere;
/// `on`, that list on any card; `off`, none; or 16-digit hashes by commas (`default` among them
/// adds the host's own). Marking every index made AMD's compiler crash, so it stays a list.
pub fn heap_nonuniform_programs() -> Vec<u64> {
    let host = if host_is_amd() && HOST_RDNA2.load(Relaxed) { RDNA2_NONUNIFORM.to_vec() } else { Vec::new() };
    parse_heap_nonuniform(&std::env::var("VIGILANTE_HEAP_NONUNIFORM").unwrap_or_default(), host)
}

fn hash16(text: &str) -> Option<u64> {
    let digits = text.strip_prefix("0x").unwrap_or(text);
    (digits.len() == 16).then(|| u64::from_str_radix(digits, 16).ok()).flatten()
}

fn parse_heap_nonuniform(value: &str, host: Vec<u64>) -> Vec<u64> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "default" => host,
        "off" | "0" | "none" => Vec::new(),
        "on" | "1" => RDNA2_NONUNIFORM.to_vec(),
        list => {
            let mut programs = Vec::new();
            let mut understood = false;
            for token in list.split(',').map(str::trim) {
                if token == "default" {
                    programs.extend(host.iter().copied());
                    understood = true;
                } else if let Some(h) = hash16(token) {
                    programs.push(h);
                    understood = true;
                }
            }
            if understood { programs } else { host }
        }
    }
}

/// Whether the program being emitted is one of [`heap_nonuniform_programs`].
pub(super) fn heap_nonuniform_here() -> bool {
    let hash = super::by_hash::current_hash();
    hash != 0 && heap_nonuniform_programs().contains(&hash)
}

/// The pixel programs translated on AMD with their killed lanes leaving at the kill instead of
/// going on with their quad, each learned from a device removal on players' cards (larp-amd
/// issues 353, 430, 476, 479, 493, 526). In order: it is searched.
const DEFAULT_NO_LIVE_QUADS: [u64; 5] = [
    0x35df_f737_5942_8365,
    0x3cc9_4e68_61d5_59cb,
    0xb375_6505_5f2f_7d3b,
    0xd361_48c3_4da5_3e8c,
    0xd791_a1dd_68be_be48,
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum NoLiveQuads {
    /// Not set: [`DEFAULT_NO_LIVE_QUADS`] on AMD, none elsewhere.
    ByHost,
    None,
    All,
    Named(Vec<u64>),
}

fn parse_no_live_quads(value: Option<&str>) -> NoLiveQuads {
    match value.map(str::trim).unwrap_or_default().to_ascii_lowercase().as_str() {
        "" => NoLiveQuads::ByHost,
        "0" | "off" | "none" => NoLiveQuads::None,
        "1" | "on" | "all" => NoLiveQuads::All,
        list => match list.split(',').map(str::trim).filter(|h| !h.is_empty()).map(hash16).collect::<Option<Vec<_>>>() {
            Some(mut named) if !named.is_empty() => {
                named.sort_unstable();
                named.dedup();
                NoLiveQuads::Named(named)
            }
            _ => NoLiveQuads::ByHost,
        },
    }
}

impl NoLiveQuads {
    fn takes(&self, amd: bool, hash: u64) -> bool {
        match self {
            Self::ByHost => amd && DEFAULT_NO_LIVE_QUADS.binary_search(&hash).is_ok(),
            Self::None => false,
            Self::All => true,
            Self::Named(named) => named.binary_search(&hash).is_ok(),
        }
    }
}

fn no_live_quads() -> &'static NoLiveQuads {
    static ASKED: std::sync::OnceLock<NoLiveQuads> = std::sync::OnceLock::new();
    ASKED.get_or_init(|| parse_no_live_quads(std::env::var("VIGILANTE_NO_LIVE_QUADS").ok().as_deref()))
}

/// Whether the pixel program `hash` is translated with its killed lanes leaving at the kill
/// (`VIGILANTE_NO_LIVE_QUADS`: `0` none, `1` every one, or hashes by commas; unset, the list above on
/// AMD).
pub(super) fn leaves_at_kills(hash: u64) -> bool {
    no_live_quads().takes(host_is_amd(), hash)
}

/// What of this module changes a translation, for the translation cache's key; empty on a card
/// that is not AMD with none of the switches set, so such a key is left as it is.
pub fn cache_key() -> String {
    let (fences, first, nonuniform) = (bvh_fences(), heap_first_lane(), heap_nonuniform_programs());
    if !host_is_amd() && !fences && !first && nonuniform.is_empty() && *no_live_quads() == NoLiveQuads::ByHost {
        return String::new();
    }
    format!("amd={} fences={fences} first={first} nonuniform={nonuniform:x?} kills={:x?}", host_is_amd(), no_live_quads())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u64 = 0x3e28_ebd6_128b_d351;
    const B: u64 = 0x3e7c_51f5_a390_d0f0;

    #[test]
    fn nothing_is_on_for_another_card() {
        TEST_HOST_AMD.set(Some(false));
        assert!(!heap_first_lane() && !bvh_fences());
        assert!(heap_nonuniform_programs().is_empty());
        assert!(DEFAULT_NO_LIVE_QUADS.iter().all(|&h| !leaves_at_kills(h)));
        assert_eq!(cache_key(), "");
        TEST_HOST_AMD.set(Some(true));
        assert!(heap_first_lane() && bvh_fences());
        assert!(DEFAULT_NO_LIVE_QUADS.iter().all(|&h| leaves_at_kills(h)));
        assert!(cache_key().starts_with("amd=true"));
        TEST_HOST_AMD.set(None);
    }

    #[test]
    fn nonuniform_values() {
        assert_eq!(parse_heap_nonuniform("", vec![A]), vec![A]);
        assert!(parse_heap_nonuniform("off", vec![A]).is_empty());
        assert_eq!(parse_heap_nonuniform("on", vec![]), vec![A]);
        assert_eq!(parse_heap_nonuniform("default, 3e7c51f5a390d0f0", vec![A]), vec![A, B]);
        assert_eq!(parse_heap_nonuniform("nonsense", vec![A]), vec![A]);
    }

    #[test]
    fn kill_lists() {
        assert!(DEFAULT_NO_LIVE_QUADS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(parse_no_live_quads(None), NoLiveQuads::ByHost);
        assert_eq!(parse_no_live_quads(Some("0")), NoLiveQuads::None);
        assert_eq!(parse_no_live_quads(Some("all")), NoLiveQuads::All);
        assert_eq!(parse_no_live_quads(Some("3e28ebd6128bd351")), NoLiveQuads::Named(vec![A]));
        assert_eq!(parse_no_live_quads(Some("junk")), NoLiveQuads::ByHost);
    }
}
