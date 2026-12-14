//! `VIGILANTE_STRICT_WORK=1` (experimental, off by default), or its finer switches
//! `VIGILANTE_STRICT_LOOPS` and `VIGILANTE_STRICT_MESH`: do not cut shader or mesh work short, and
//! the counts that say, in every build, what was cut in a run.
//!
//! Inherited from larp, on by default (this module changes none of it):
//!
//! * a translated loop is left after 128 iterations in a pixel program, 256 in a vertex or mesh
//!   program, 4,096 in a compute program (`vg-shader` `lower::count_iteration`); loops that count to
//!   a literal are exempt. `VIGILANTE_STRICT_LOOPS` names one cap for every stage
//!   (`vg_shader::emit::strict_loops`). Whether a lane hit the cap is NOT counted in a release
//!   build: it needs a store by the program into a buffer (the diagnostics build's loop report),
//!   which costs early depth tests in pixel programs and changes every translation, so it stays in
//!   the diagnostics build (`VIGILANTE_LOOP_REPORT`).
//! * a direct `DispatchMesh(x, y, z)` runs x only; with `VIGILANTE_STRICT_MESH=1` it runs
//!   `(x, y, z)` within what D3D12 allows ([`mesh_groups`]).
//! * an indirect `DispatchMeshX` is dropped. It stays dropped with the option on: the layer does not
//!   know that call's argument format or address space well enough to run it, and running it wrongly
//!   would read the wrong memory. It is counted, and the report says the option does not cover it.
//! * the indirect clamp (`crate::indirect`) in a release build covers only the indirect dispatches
//!   of the programs run "in parts" (two parts of 65,535 groups); other ExecuteIndirect records,
//!   draws and mesh ones, run as the title made them. What the clamp empties runs on the GPU and is not
//!   counted in a release build; the dispatches that go through it are.

use std::ffi::OsStr;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;

/// The most groups in one dimension of a mesh dispatch, and in all (D3D12's limits).
pub(crate) const MESH_DIM: u32 = 65_535;
pub(crate) const MESH_TOTAL: u64 = 1 << 22;

/// Whether the switch's value turns it on: `1` only.
pub(crate) fn is_on(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

fn flag(name: &str, umbrella: bool) -> bool {
    umbrella || is_on(std::env::var_os(name).as_deref())
}

/// `VIGILANTE_STRICT_MESH=1` (or `VIGILANTE_STRICT_WORK=1`): direct mesh dispatches run y and z.
pub(crate) fn strict_mesh() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let umbrella = is_on(std::env::var_os("VIGILANTE_STRICT_WORK").as_deref());
        let on = flag("VIGILANTE_STRICT_MESH", umbrella);
        if on {
            tracing::warn!(
                "strict mesh is ON (VIGILANTE_STRICT_MESH=1 or VIGILANTE_STRICT_WORK=1, experimental, not played): a direct \
                 mesh dispatch runs its y and z groups; an indirect DispatchMeshX is still dropped"
            );
        }
        on
    })
}

/// Said once at the start, when the shader translation settings are made (`shader_cache`):
/// strict loops are on, with the cap, and the shader cache is a different one.
pub(crate) fn said_loops(cap: u32) {
    tracing::warn!(
        cap,
        "strict loops is ON (VIGILANTE_STRICT_LOOPS or VIGILANTE_STRICT_WORK=1, experimental, not played): translated loops are cut at \
         {cap} iterations in every stage instead of 128 (pixel) / 256 (vertex, mesh) / 4,096 (compute); shaders are translated \
         again for it (a cache of its own), and a pixel loop that reads data the host has not mirrored yet can hang the card"
    );
}

/// How a direct mesh dispatch is run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mesh {
    /// Run these groups.
    Run([u32; 3]),
    /// Asks more than D3D12 allows with the option on: not run (counted).
    Over,
}

/// The groups a direct `DispatchMesh(x, y, z)` runs. Off: x only (y and z dropped, as larp does;
/// x past 65,535 is cut by the caller). On: all three, if each is at most 65,535 and the product
/// at most 2^22 (D3D12's limits), else not run.
pub(crate) fn mesh_groups(strict: bool, [x, y, z]: [u32; 3]) -> Mesh {
    if !strict {
        return Mesh::Run([x, 1, 1]);
    }
    let fits = x <= MESH_DIM && y <= MESH_DIM && z <= MESH_DIM && u64::from(x) * u64::from(y) * u64::from(z) <= MESH_TOTAL;
    if fits { Mesh::Run([x, y, z]) } else { Mesh::Over }
}

static MESH_DIRECT: AtomicU64 = AtomicU64::new(0);
static MESH_YZ: AtomicU64 = AtomicU64::new(0);
static MESH_YZ_RUN: AtomicU64 = AtomicU64::new(0);
static MESH_YZ_OVER: AtomicU64 = AtomicU64::new(0);
static MESH_X_CUT: AtomicU64 = AtomicU64::new(0);
static MESH_X_DROPPED: AtomicU64 = AtomicU64::new(0);
static INDIRECT_MESH_DROPPED: AtomicU64 = AtomicU64::new(0);
static INDIRECT_IN_PARTS: AtomicU64 = AtomicU64::new(0);

/// A direct mesh dispatch asked for `[x, y, z]` and `ran` as `how` (`None`: dropped before it ran).
pub(crate) fn direct_mesh(asked: [u32; 3], how: Mesh) {
    MESH_DIRECT.fetch_add(1, Relaxed);
    if asked[1] != 1 || asked[2] != 1 {
        MESH_YZ.fetch_add(1, Relaxed);
        match how {
            Mesh::Run([_, y, z]) if y == asked[1] && z == asked[2] => {
                MESH_YZ_RUN.fetch_add(1, Relaxed);
            }
            Mesh::Over => {
                MESH_YZ_OVER.fetch_add(1, Relaxed);
            }
            Mesh::Run(_) => {}
        }
    }
}

/// A mesh dispatch of more than 65,535 groups in x was cut to that (either option state).
pub(crate) fn mesh_x_cut() {
    MESH_X_CUT.fetch_add(1, Relaxed);
}

/// A mesh dispatch was dropped for a reason other than the above (no pipeline, masked out).
pub(crate) fn mesh_not_run() {
    MESH_X_DROPPED.fetch_add(1, Relaxed);
}

/// An indirect `DispatchMeshX` was dropped (always, either option state).
pub(crate) fn indirect_mesh_dropped() {
    INDIRECT_MESH_DROPPED.fetch_add(1, Relaxed);
}

/// An indirect dispatch went through the clamp, in parts (the only records the release clamp touches).
pub(crate) fn indirect_in_parts() {
    INDIRECT_IN_PARTS.fetch_add(1, Relaxed);
}

/// The counts since the start, in the order [`line`] names them.
pub(crate) fn counts() -> [u64; 8] {
    [
        &MESH_DIRECT,
        &MESH_YZ,
        &MESH_YZ_RUN,
        &MESH_YZ_OVER,
        &MESH_X_CUT,
        &MESH_X_DROPPED,
        &INDIRECT_MESH_DROPPED,
        &INDIRECT_IN_PARTS,
    ]
    .map(|c| c.load(Relaxed))
}

/// The one line of the frame report. `loops`: the cap strict loops run with (`None`: off).
pub(crate) fn line(counts: [u64; 8], strict_mesh: bool, loops: Option<u32>) -> String {
    let [direct, yz, yz_run, yz_over, x_cut, not_run, indirect_dropped, in_parts] = counts;
    let loops = match loops {
        Some(cap) => format!("strict loops ON (every loop cut at {cap} iterations)"),
        None => "strict loops off (loops cut at 128 pixel / 256 vertex and mesh / 4096 compute)".to_owned(),
    };
    let mesh = if strict_mesh {
        format!("strict mesh ON (y and z run: {yz_run} of {yz}, {yz_over} over D3D12's limits not run)")
    } else {
        format!("strict mesh off (y and z dropped: {yz} dispatches had y or z over 1)")
    };
    format!(
        "shader and mesh work: {loops}; loop-cap hits: not counted in a release build; direct mesh dispatches {direct} ({mesh}); \
         mesh x cut to 65,535: {x_cut}; mesh dispatches not run: {not_run}; indirect DispatchMeshX dropped: {indirect_dropped} \
         (dropped with the option on or off); indirect dispatches through the clamp in parts: {in_parts} (what the clamp \
         empties is not counted in a release build)"
    )
}

/// Said by the frame report: the counts so far, one line.
pub(crate) fn report() {
    tracing::info!("{}", line(counts(), strict_mesh(), vg_shader::emit::strict_loops()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_turns_a_switch_on() {
        assert!(!is_on(None));
        for v in ["", "0", "true", "2", "on"] {
            assert!(!is_on(Some(OsStr::new(v))), "{v}");
        }
        assert!(is_on(Some(OsStr::new("1"))));
    }

    #[test]
    fn off_runs_x_only_as_before() {
        assert_eq!(mesh_groups(false, [7, 1, 1]), Mesh::Run([7, 1, 1]));
        assert_eq!(mesh_groups(false, [7, 3, 2]), Mesh::Run([7, 1, 1]));
        assert_eq!(mesh_groups(false, [0, 3, 2]), Mesh::Run([0, 1, 1]));
    }

    #[test]
    fn on_runs_y_and_z_within_d3d12s_limits() {
        assert_eq!(mesh_groups(true, [7, 3, 2]), Mesh::Run([7, 3, 2]));
        assert_eq!(mesh_groups(true, [65_535, 1, 1]), Mesh::Run([65_535, 1, 1]));
        assert_eq!(mesh_groups(true, [65_536, 1, 1]), Mesh::Over);
        assert_eq!(mesh_groups(true, [1, 65_536, 1]), Mesh::Over);
        assert_eq!(mesh_groups(true, [1, 1, 65_536]), Mesh::Over);
        assert_eq!(mesh_groups(true, [2048, 2048, 2]), Mesh::Over, "2^23 groups");
        assert_eq!(mesh_groups(true, [2048, 2048, 1]), Mesh::Run([2048, 2048, 1]), "2^22 groups");
        assert_eq!(mesh_groups(true, [u32::MAX, u32::MAX, u32::MAX]), Mesh::Over, "no overflow");
    }

    #[test]
    fn a_direct_dispatch_counts_y_and_z_by_what_ran() {
        let before = counts();
        direct_mesh([5, 1, 1], Mesh::Run([5, 1, 1]));
        direct_mesh([5, 2, 1], Mesh::Run([5, 1, 1])); // option off: dropped y
        direct_mesh([5, 2, 3], Mesh::Run([5, 2, 3])); // option on
        direct_mesh([5, 70_000, 1], Mesh::Over);
        let after = counts();
        assert_eq!(after[0] - before[0], 4, "direct");
        assert_eq!(after[1] - before[1], 3, "y or z over 1");
        assert_eq!(after[2] - before[2], 1, "y and z run");
        assert_eq!(after[3] - before[3], 1, "over the limits");
    }

    #[test]
    fn the_line_says_what_was_cut_and_what_is_not_counted() {
        let off = line([10, 2, 0, 0, 1, 0, 4, 6], false, None);
        for want in [
            "strict loops off",
            "loop-cap hits: not counted",
            "direct mesh dispatches 10",
            "strict mesh off (y and z dropped: 2",
            "indirect DispatchMeshX dropped: 4",
            "through the clamp in parts: 6",
        ] {
            assert!(off.contains(want), "{want}: {off}");
        }
        let on = line([10, 2, 2, 0, 0, 0, 0, 0], true, Some(1 << 20));
        assert!(on.contains("strict loops ON (every loop cut at 1048576") && on.contains("strict mesh ON (y and z run: 2 of 2"), "{on}");
    }
}
