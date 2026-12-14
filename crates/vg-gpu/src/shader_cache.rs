//! Translated shaders kept on disk (decision 0003): under the configured
//! cache folder, keyed by the container's content, by the translator
//! that translated it (the BLAKE3 of its sources and settings, [`build`]),
//! and by the rules by hash that apply to the container's program
//! (`vg_shader::emit::rules_for`), so a changed translator never serves
//! an old translation, one that did not change keeps its translations
//! through a rebuild, and a rule by hash edited, added or removed translates
//! again only the programs it applies to. Entries go through
//! `vg-pipeline`'s content-addressed cache, which writes them
//! atomically; an entry that does not read back is translated again.
//!
//! The entry is our own encoding of [`HostShader`]: a field added to it
//! must be added to `encode` and `decode` too (entries of older builds
//! are ignored anyway).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vg_pipeline::{Cache, Converter};
use vg_shader::emit::{HostShader, StaticSampler, UserData};
use vg_shader::resource::RootIndexedView;
use vg_shader::{HwStage, RootType};

static CACHE: OnceLock<Cache> = OnceLock::new();
/// With `VIGILANTE_CACHE_ARCHIVE=1` (`crate::cache_archive`): the packed cache that
/// replaces the loose files, or nothing if it could not be opened.
static ARCHIVE: OnceLock<Option<vg_pipeline::archive::Archive>> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

/// Keeps translated shaders in `dir` from now on (with the packed cache on, in the
/// archive beside it instead: `dir` itself is not read or written).
pub fn use_shader_cache(dir: PathBuf) {
    if crate::cache_archive::enabled() {
        let archive = crate::cache_archive::open(&dir.with_file_name("archive"), "shaders");
        let _ = ARCHIVE.set(archive);
        if let Some(Some(archive)) = ARCHIVE.get() {
            crate::cache_archive::register("shaders", archive);
        }
        return;
    }
    match Cache::open(dir) {
        Ok(cache) => {
            let _ = CACHE.set(cache);
        }
        Err(e) => tracing::warn!(error = %e, "shader cache: cannot be opened, every shader is translated afresh"),
    }
}

/// Shaders found in the cache and translated since the start.
pub(crate) fn counts() -> (u64, u64) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

/// The version the build hash names. Raise it only on purpose: every cached translation is then made again.
const KEY_VERSION: &str = "3.1.0";

/// What identifies this translator: the BLAKE3 of its sources
/// (`vg_shader::sources`: the rules by hash are not among them, each
/// program's key takes its own, [`cached`]), of this file (the entries' encoding), of
/// the frozen key version (`KEY_VERSION`), and of the translation settings it runs with (the loop limit, the view heap's null slot and the
/// end of the title's slots there, the clean-up passes, and every
/// `LARP_` switch a translation reads, `vg_shader::SWITCHES`).
fn build() -> &'static [u8; 32] {
    static BUILD: OnceLock<[u8; 32]> = OnceLock::new();
    BUILD.get_or_init(|| {
        let limit = vg_shader::emit::loop_limit();
        if limit != vg_shader::emit::DEFAULT_LOOP_LIMIT {
            tracing::info!(
                limit,
                "VIGILANTE_SHADER_LOOP_LIMIT: translated loops stop sooner"
            );
        }
        let mut hash = blake3::Hasher::new();
        // The text of this file at 3.1.0 is hashed, not the live file (`shader_cache_key.txt`, a frozen
        // copy): keys of entries cached by 3.1.0, loose or packed by `vigilante shaders migrate`,
        // stay valid while hooks are added here. `encoding_is_the_one_the_key_names` pins the encoding;
        // change the encoding and the key text together.
        for source in vg_shader::sources().iter().copied().chain([include_str!("shader_cache_key.txt")]) {
            hash.update(&(source.len() as u64).to_le_bytes());
            hash.update(source.as_bytes());
        }
        // The version of the key is frozen at 3.1.0, not the package version: a release (or an RC) with the
        // same translator keeps the shader caches of 3.1.0 valid (`the_key_names_a_frozen_version`).
        hash.update(KEY_VERSION.as_bytes());
        hash.update(&limit.to_le_bytes());
        // `VIGILANTE_STRICT_LOOPS` / `VIGILANTE_STRICT_WORK=1` (experimental): the cap it names is part of
        // the translation, so a run with it has a cache of its own and the first start translates the
        // loops again. Only when on: a run without it keeps the key it had.
        if let Some(cap) = vg_shader::emit::strict_loops() {
            hash.update(b"strict-loops");
            hash.update(&cap.to_le_bytes());
            crate::strictwork::said_loops(cap);
        }
        // So are the view heap's null slot (it differs by host GPU) and the
        // null slot that ends the title's slots there (it follows from the
        // host's own regions, `descriptor/host.rs`): a translation cached
        // with another clamp must not be served.
        crate::descriptor::host::probe_view_limit();
        hash.update(&vg_shader::emit::view_heap_limit().to_le_bytes());
        hash.update(&vg_shader::emit::view_title_limit().to_le_bytes());
        // And whether the host runs waves of 32 (wave64 programs are made
        // for them then): known once the host is made, as it is now.
        hash.update(&[u8::from(vg_shader::emit::host_uses_wave32())]);
        // And what an AMD card is translated differently with (empty on another card).
        hash.update(vg_shader::emit::amd_cache_key().as_bytes());
        // So are the switches a translation reads: without them here a
        // run with a translator switch set is served the translations an
        // earlier run of the same executable cached with the switch unset.
        for name in vg_shader::SWITCHES {
            hash.update(name.as_bytes());
            hash.update(b"=");
            if let Some(value) = std::env::var_os(name) {
                hash.update(value.as_encoded_bytes());
            }
            hash.update(&[0]);
        }
        // And which clean-up passes ran over the translated code.
        hash.update(&vg_shader::emit::shader_opt().to_le_bytes());
        *hash.finalize().as_bytes()
    })
}

/// The translation of a console shader container, from the cache when
/// there is one.
pub(crate) fn host_shader(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| vg_shader::emit::translate(c).map_err(|e| e.to_string());
    translation(container, "shader.dxil", translate)
}

/// The quad mask variant of a pixel program's translation
/// (`vg_shader::emit::translate_quad_masked`), from the cache when there
/// is one: an entry of its own, beside the program's translation.
pub(crate) fn host_shader_quad_masked(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| vg_shader::emit::translate_quad_masked(c).map_err(|e| e.to_string());
    translation(container, "shader-quad-mask.dxil", translate)
}

fn translation(
    container: &[u8],
    id: &'static str,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    if let Some(archive) = ARCHIVE.get() {
        let Some(archive) = archive else { return translate(container) };
        return packed(
            archive,
            id,
            build(),
            vg_shader::emit::host_uses_wave32(),
            vg_shader::emit::differs_by_diagnostics(container),
            &vg_shader::emit::rules_for(container),
            container,
            translate,
        );
    }
    match CACHE.get() {
        Some(cache) => cached(
            cache,
            id,
            build(),
            vg_shader::emit::host_uses_wave32(),
            vg_shader::emit::differs_by_diagnostics(container),
            &vg_shader::emit::rules_for(container),
            container,
            translate,
        ),
        None => translate(container),
    }
}

/// The cache entry's converter: the build, host wave mode, diagnostics mark,
/// rules and container in ([`KEYED`] bytes before the container), the encoded
/// translation out. `ran` tells a miss from a hit.
struct Translate<F> {
    /// The converter's name: the translation or its quad mask variant.
    id: &'static str,
    translate: F,
    ran: AtomicBool,
}

impl<F: Fn(&[u8]) -> Result<HostShader, String> + Send + Sync> Converter for Translate<F> {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> u32 {
        // Version 1 did not distinguish translations made for 32-lane hosts.
        CONVERTER_VERSION
    }
    fn convert(&self, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.ran.store(true, Ordering::Relaxed);
        let shader = (self.translate)(&input[KEYED..]).map_err(anyhow::Error::msg)?;
        let _zone = vg_tracy::zone!("shader cache: encode");
        Ok(encode(&shader))
    }
}

/// The converter's version, in every key (loose or packed).
const CONVERTER_VERSION: u32 = 2;

/// The key's bytes before the container: the build, the host wave mode, the
/// diagnostics mark and the rules.
const KEYED: usize = 32 + 1 + 1 + 32;

/// `diagnostics`: whether this build's translation of the container is one a
/// build without the diagnostics feature does not make
/// (`vg_shader::emit::differs_by_diagnostics`). Only those entries are
/// kept apart: every other translation is the same in both builds, which
/// share them. `rules`: the digest of the rules by hash that apply to the
/// container's program (`vg_shader::emit::rules_for`).
fn cached(
    cache: &Cache,
    id: &'static str,
    build: &[u8; 32],
    wave32: bool,
    diagnostics: bool,
    rules: &[u8; 32],
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    let input = [&build[..], &[u8::from(wave32)], &[u8::from(diagnostics)], &rules[..], container].concat();
    debug_assert_eq!(input.len(), KEYED + container.len());
    let converter = Translate {
        id,
        translate,
        ran: AtomicBool::new(false),
    };
    for _ in 0..2 {
        let path = cache
            .get_or_convert(&converter, &input)
            .map_err(|e| format!("{e:#}"))?;
        let read = {
            let _zone = vg_tracy::zone!("shader cache: read");
            std::fs::read(&path).ok().and_then(|b| decode(&b))
        };
        if let Some(shader) = read {
            let (counter, what) = if converter.ran.load(Ordering::Relaxed) {
                (&MISSES, "translated and cached")
            } else {
                (&HITS, "from the cache")
            };
            counter.fetch_add(1, Ordering::Relaxed);
            tracing::trace!(path = %path.display(), "shader cache: {what}");
            return Ok(shader);
        }
        tracing::debug!(path = %path.display(), "shader cache: entry unreadable, translated again");
        let _ = std::fs::remove_file(&path);
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    (converter.translate)(container)
}

/// [`cached`] in the packed cache: the very key of the loose entry (so what `vigilante shaders
/// migrate create` packed from a loose cache is found: the first 16 bytes of the 32-byte key, the
/// package version inside it as in the loose cache), an entry found is served, one not found is
/// translated, encoded and queued for the archive's writer: no disk call on this thread. Public so
/// the migration's round-trip test can drive it.
#[doc(hidden)]
pub fn packed(
    archive: &vg_pipeline::archive::Archive,
    id: &'static str,
    build: &[u8; 32],
    wave32: bool,
    diagnostics: bool,
    rules: &[u8; 32],
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    use vg_pipeline::archive::Lookup;
    let key = {
        let looking = vg_tracy::zone!("cache: look up");
        let input = [&build[..], &[u8::from(wave32)], &[u8::from(diagnostics)], &rules[..], container].concat();
        let key = vg_pipeline::CacheKey::from_slices(id, CONVERTER_VERSION, &[&input]);
        drop(looking);
        vg_pipeline::archive::key_of(key.as_bytes())
    };
    let replace = match archive.get(&key, true) {
        Lookup::Hit(bytes) => {
            let _zone = vg_tracy::zone!("shader cache: read");
            if let Some(shader) = decode(&bytes) {
                HITS.fetch_add(1, Ordering::Relaxed);
                return Ok(shader);
            }
            tracing::debug!(id, "shader cache: archive entry unreadable, translated again");
            true
        }
        Lookup::Damaged => true,
        Lookup::Absent | Lookup::Untagged => false,
    };
    let shader = translate(container)?;
    let bytes = {
        let _zone = vg_tracy::zone!("shader cache: encode");
        encode(&shader)
    };
    MISSES.fetch_add(1, Ordering::Relaxed);
    // What a later run reads back is what this one returns, as with the loose cache.
    let served = decode(&bytes).unwrap_or(shader);
    archive.put(key, bytes.into(), replace);
    Ok(served)
}

/// Whether the bytes of a loose cache file are a whole translated shader (the check a read does).
pub fn entry_is_whole(bytes: &[u8]) -> bool {
    decode(bytes).is_some()
}

const MAGIC: &[u8; 4] = b"VSH1";
const STAGES: [HwStage; 8] = [
    HwStage::Ls,
    HwStage::Hs,
    HwStage::Es,
    HwStage::Gs,
    HwStage::Vs,
    HwStage::Ps,
    HwStage::Ms,
    HwStage::Cs,
];

fn root_code(r: RootType) -> u32 {
    match r {
        RootType::Constants => 0,
        RootType::Descriptor => 1,
        RootType::Table => 2,
        RootType::ImmediateSampler => 3,
        RootType::ResourceHeap => 4,
        RootType::SamplerHeap => 5,
        RootType::Other(x) => 6 + x,
    }
}

fn root_type(code: u32) -> RootType {
    match code {
        0 => RootType::Constants,
        1 => RootType::Descriptor,
        2 => RootType::Table,
        3 => RootType::ImmediateSampler,
        4 => RootType::ResourceHeap,
        5 => RootType::SamplerHeap,
        x => RootType::Other(x - 6),
    }
}

/// Little-endian words and length-prefixed lists.
fn encode(s: &HostShader) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    let stage = STAGES.iter().position(|&x| x == s.stage).unwrap_or(0) as u32;
    word(&mut out, stage);
    word(&mut out, s.dxil.len() as u32);
    out.extend(&s.dxil);
    word(&mut out, s.user_data.len() as u32);
    for u in &s.user_data {
        for v in [u.index, u32::from(u.slot), root_code(u.root), u.dword] {
            word(&mut out, v);
        }
    }
    word(&mut out, s.samplers.len() as u32);
    for sampler in &s.samplers {
        for &v in sampler {
            word(&mut out, v);
        }
    }
    word(&mut out, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [u, v, w] = t.address;
        let words = [
            t.filter,
            u,
            v,
            w,
            t.mip_lod_bias.to_bits(),
            t.max_anisotropy,
            t.comparison,
            t.border,
            t.min_lod.to_bits(),
            t.max_lod.to_bits(),
        ];
        for v in words {
            word(&mut out, v);
        }
    }
    for slots in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] {
        word(&mut out, slots.len() as u32);
        out.extend(slots);
    }
    word(&mut out, s.root_indexed_views.len() as u32);
    for view in &s.root_indexed_views {
        for value in [
            u32::from(view.table_slot),
            u32::from(view.constant_slot),
            view.constant_dword,
            view.byte_offset,
            u32::from(view.shift),
        ] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.half_views.len() as u32);
    for &(slot, dword) in &s.half_views {
        word(&mut out, u32::from(slot));
        word(&mut out, dword);
    }
    word(&mut out, s.half_accesses);
    for n in s.lds_meetings {
        word(&mut out, n);
    }
    word(&mut out, s.constant_reads.len() as u32);
    for &(slot, dword, end, computed) in &s.constant_reads {
        for value in [u32::from(slot), dword, end, computed] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.slot_views.len() as u32);
    for &(slot, entry) in &s.slot_views {
        word(&mut out, u32::from(slot));
        word(&mut out, entry);
    }
    out
}

fn decode(bytes: &[u8]) -> Option<HostShader> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let (head, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some(head)
        }
        fn word(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn list(&mut self) -> Option<Vec<u8>> {
            let n = self.word()? as usize;
            Some(self.take(n)?.to_vec())
        }
    }
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return None;
    }
    let stage = *STAGES.get(r.word()? as usize)?;
    let dxil = r.list()?;
    let n = r.word()? as usize;
    let mut user_data = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        user_data.push(UserData {
            index: r.word()?,
            slot: u8::try_from(r.word()?).ok()?,
            root: root_type(r.word()?),
            dword: r.word()?,
        });
    }
    let n = r.word()? as usize;
    let mut samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        samplers.push([r.word()?, r.word()?, r.word()?, r.word()?]);
    }
    let n = r.word()? as usize;
    let mut static_samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        static_samplers.push(StaticSampler {
            filter: r.word()?,
            address: [r.word()?, r.word()?, r.word()?],
            mip_lod_bias: f32::from_bits(r.word()?),
            max_anisotropy: r.word()?,
            comparison: r.word()?,
            border: r.word()?,
            min_lod: f32::from_bits(r.word()?),
            max_lod: f32::from_bits(r.word()?),
        });
    }
    let root_cbvs = r.list()?;
    let root_srvs = r.list()?;
    let root_uavs = r.list()?;
    let n = r.word()? as usize;
    let mut root_indexed_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        root_indexed_views.push(RootIndexedView {
            table_slot: u8::try_from(r.word()?).ok()?,
            constant_slot: u8::try_from(r.word()?).ok()?,
            constant_dword: r.word()?,
            byte_offset: r.word()?,
            shift: u8::try_from(r.word()?).ok().filter(|&s| s < 32)?,
        });
    }
    let n = r.word()? as usize;
    let mut half_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        half_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let half_accesses = r.word()?;
    let lds_meetings = [r.word()?, r.word()?];
    let n = r.word()? as usize;
    let mut constant_reads = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        constant_reads.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut slot_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        slot_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    r.0.is_empty().then_some(HostShader {
        stage,
        dxil,
        user_data,
        samplers,
        static_samplers,
        root_cbvs,
        root_srvs,
        root_uavs,
        root_indexed_views,
        half_views,
        half_accesses,
        lds_meetings,
        constant_reads,
        slot_views,
    })
}

#[cfg(test)]
#[path = "../../vg-shader/tests/page_boundaries/dispatch.rs"]
mod page_boundary;

#[cfg(test)]
#[test]
#[ignore = "requires D3D12 with shader model 6.6"]
fn page_boundary_shader_cache_replays_dispatch() {
    use vg_shader::emit::{self, host::Host};

    let host = Host::new().expect("D3D12 host");
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vg-shader-boundary-{}-{unique}", std::process::id()));
    let cache = Cache::open(&dir).expect("create empty shader cache");
    let lookup = |cache: &Cache, container: &[u8], translate: fn(&[u8]) -> Result<HostShader, String>| {
        let build = build();
        cached(
            cache,
            "shader.dxil",
            build,
            emit::host_uses_wave32(),
            emit::differs_by_diagnostics(container),
            &emit::rules_for(container),
            container,
            translate,
        )
        .expect("load shader translation")
    };

    let before = counts();
    page_boundary::resident_boundary_load(&host, |container| {
        lookup(&cache, container, |bytes| emit::translate(bytes).map_err(|e| e.to_string()))
    });
    assert_eq!(counts(), (before.0, before.1 + 1), "cold dispatch must translate");

    let cache = Cache::open(&dir).expect("reopen populated shader cache");
    page_boundary::resident_boundary_load(&host, |container| {
        lookup(&cache, container, |_| panic!("disk cache did not serve the translation"))
    });
    assert_eq!(counts(), (before.0 + 1, before.1 + 1), "warm dispatch must load from disk");
    std::fs::remove_dir_all(dir).expect("remove test shader cache");
}

#[cfg(test)]
mod entry_check_tests {
    use super::*;

    fn shader() -> HostShader {
        HostShader {
            stage: HwStage::Ps,
            dxil: vec![7; 300],
            user_data: Vec::new(),
            samplers: vec![[1, 2, 3, 4]],
            static_samplers: Vec::new(),
            root_cbvs: vec![0, 1],
            root_srvs: Vec::new(),
            root_uavs: Vec::new(),
            root_indexed_views: Vec::new(),
            half_views: Vec::new(),
            half_accesses: 0,
            lds_meetings: [0, 0],
            constant_reads: vec![(1, 2, 3, 4)],
            slot_views: Vec::new(),
        }
    }

    /// The migration tool (`vigilante shaders migrate`) trusts this check on loose cache files.
    #[test]
    fn a_whole_loose_entry_passes_the_migration_check_and_a_cut_or_foreign_one_does_not() {
        let bytes = encode(&shader());
        assert!(entry_is_whole(&bytes));
        assert!(!entry_is_whole(&bytes[..bytes.len() - 1]), "a cut entry");
        assert!(!entry_is_whole(&[]) && !entry_is_whole(b"VSH2 not ours"), "an empty or foreign file");
    }
}

#[doc(hidden)]
#[cfg_attr(not(test), allow(dead_code))]
fn synthetic_shader(tag: u8) -> HostShader {
    HostShader {
        stage: HwStage::Ps,
        dxil: vec![tag; 300],
        user_data: Vec::new(),
        samplers: vec![[1, 2, 3, 4]],
        static_samplers: Vec::new(),
        root_cbvs: vec![0, 1],
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0, 0],
        constant_reads: vec![(1, 2, 3, 4)],
        slot_views: Vec::new(),
    }
}

/// A whole synthetic cache entry (the encoding of a small shader made from `tag`), for the
/// migration's round-trip test in another crate.
#[doc(hidden)]
pub fn synthetic_entry(tag: u8) -> Vec<u8> {
    encode(&synthetic_shader(tag))
}

#[cfg(test)]
mod packed_tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use vg_pipeline::archive::Archive;

    use super::synthetic_shader as shader;

    fn scratch(what: &str) -> PathBuf {
        let dir = std::env::var_os("CARGO_TARGET_DIR").map_or_else(std::env::temp_dir, PathBuf::from).join("archive-tests").join(format!("{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_translation_is_made_once_and_a_build_of_another_version_misses() {
        let dir = scratch("shader");
        let calls = AtomicU32::new(0);
        let rules = [9u8; 32];
        let run = |archive: &Archive, build: &[u8; 32], container: &[u8]| {
            packed(archive, "shader.dxil", build, false, false, &rules, container, |c| {
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(shader(c[0]))
            })
            .unwrap()
        };
        let (this, other) = ([7u8; 32], [8u8; 32]);
        {
            let a = Archive::open(&dir, "shaders", "3.1.0").unwrap();
            assert_eq!(run(&a, &this, &[5, 5, 5]), shader(5));
            assert_eq!(run(&a, &this, &[5, 5, 5]), shader(5), "a second ask is served, not translated");
            assert_eq!(calls.load(Ordering::Relaxed), 1);
        }
        let b = Archive::open(&dir, "shaders", "3.1.0").unwrap();
        assert_eq!(run(&b, &this, &[5, 5, 5]), shader(5), "a later run is served");
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        // The build hash holds the package version: another version's key is another entry.
        assert_eq!(run(&b, &other, &[5, 5, 5]), shader(5));
        assert_eq!(calls.load(Ordering::Relaxed), 2, "a different version is a miss");
        // A translation that fails is not kept.
        let failed = packed(&b, "shader.dxil", &this, false, false, &rules, &[8], |_| Err("no".to_owned()));
        assert_eq!(failed, Err("no".to_owned()));
        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The loose key and the packed key are one: the first 16 bytes of the entry's file name.
    #[test]
    fn the_packed_key_is_the_loose_entrys_name() {
        let input = [1u8, 2, 3, 4, 5];
        let key = vg_pipeline::CacheKey::from_slices("shader.dxil", CONVERTER_VERSION, &[&input]);
        let hex = key.to_hex();
        let packed = vg_pipeline::archive::key_of(key.as_bytes());
        let from_name: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        assert_eq!(packed.to_vec(), from_name);
        assert_eq!(CONVERTER_VERSION, 2, "the loose entries of 3.1.0 were made with converter version 2");
    }

    /// What keeps a 3.1.0 cache valid: the build hash takes the frozen copy of this file's 3.1.0
    /// text and the entries' encoding is the one that text names. Change the encoding and this
    /// test fails: then make a new key text on purpose (every cached shader is then translated again).
    #[test]
    fn encoding_is_the_one_the_key_names() {
        assert_eq!(
            blake3::hash(include_str!("shader_cache_key.txt").as_bytes()).to_hex().as_str(),
            "2f6e70d702c4b35c81c5c729c7070ef98d7699a084c37abf508bf17115219d28",
            "the frozen key text was edited"
        );
        assert_eq!(blake3::hash(&encode(&shader(3))).to_hex().as_str(), "715d73db2623bafe68c3bbc004ed6b40a392bd39901576e2adfcb844cce05463", "the encoding of a shader changed");
        assert!(decode(&encode(&shader(3))).is_some());
    }

    /// A version bump (3.1.1, a release candidate) must not change the key of the translations cached by 3.1.0.
    #[test]
    fn the_key_names_a_frozen_version() {
        assert_eq!(KEY_VERSION, "3.1.0", "changing this makes every user translate every shader again");
    }

    #[test]
    fn the_switch_is_off_without_the_variable() {
        // `enabled` reads the variable once per process; this test only holds where it is unset.
        if std::env::var_os("VIGILANTE_CACHE_ARCHIVE").is_none() {
            assert!(!crate::cache_archive::enabled());
        }
    }
}
