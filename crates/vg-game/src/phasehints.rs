//! What can be said about a render phase the title's phase table gives no name (`hooks::RenderPhases::names`):
//! where it sits among the named ones, and, for the few seen in play, a guess of what it is. Only for the log of
//! `VIGILANTE_GPU_PASSES_DETAIL`; nothing here changes how a phase is recorded or named in the profiler.
//!
//! fragile: the phase numbers are the title's order of creation, and the neighbours are only a hint, because a number
//! between two named ones is not known to be the same kind of work (the named ids are not contiguous in what they
//! draw). A guess is a guess: it is printed with the word "guess" and is dropped once a log's shader names say
//! otherwise.

/// Guesses for the unnamed phases seen in a heavy outdoor scene of the Xbox Series master build, from where they sit
/// in the table and what the table says of their neighbours. Not verified against the title's code.
const GUESSES: &[(u32, &str)] = &[
    (13, "scene, before post effects"),
    (14, "scene, late draws (water or particles?)"),
    (36, "after the g-buffer, before ped damage"),
    (67, "g-buffer, main geometry batch"),
    (68, "g-buffer, main geometry batch (second part)"),
    (71, "g-buffer, lod follow-up (between lod and cutout)"),
    (75, "g-buffer, between decals and trees"),
    (84, "after g-buffer, last"),
];

/// The named phases next to `id` in `names` (sorted by id or not): the nearest below and the nearest above.
pub fn neighbours<'a>(names: &[(u32, &'a str)], id: u32) -> (Option<(u32, &'a str)>, Option<(u32, &'a str)>) {
    let below = names.iter().copied().filter(|(n, _)| *n < id).max_by_key(|(n, _)| *n);
    let above = names.iter().copied().filter(|(n, _)| *n > id).min_by_key(|(n, _)| *n);
    (below, above)
}

/// The note of an unnamed phase `id`: its neighbours, and a guess where one is kept.
pub fn hint(names: &[(u32, &str)], id: u32) -> String {
    let (below, above) = neighbours(names, id);
    let mut o = String::from("unnamed");
    match (below, above) {
        (Some((a, an)), Some((b, bn))) => o.push_str(&format!(", between {a}: {an} and {b}: {bn}")),
        (Some((a, an)), None) => o.push_str(&format!(", after {a}: {an}")),
        (None, Some((b, bn))) => o.push_str(&format!(", before {b}: {bn}")),
        (None, None) => {}
    }
    if let Some((_, g)) = GUESSES.iter().find(|(n, _)| *n == id) {
        o.push_str(&format!("; guess: {g}"));
    }
    o
}

/// For every id 0..256 the table does not name: (`"phase <id>"`, [`hint`]).
pub fn hints(names: &[(u32, &str)]) -> Vec<(String, String)> {
    (0..256u32).filter(|id| !names.iter().any(|(n, _)| n == id)).map(|id| (format!("phase {id}"), hint(names, id))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[(u32, &str)] = &[(66, "g-buffer, first"), (65, "g-buffer, depth prepass"), (69, "g-buffer, batch lod"), (82, "g-buffer, last")];

    #[test]
    fn neighbours_are_the_nearest_named_below_and_above_whatever_the_order() {
        assert_eq!(neighbours(NAMES, 67), (Some((66, "g-buffer, first")), Some((69, "g-buffer, batch lod"))));
        assert_eq!(neighbours(NAMES, 10), (None, Some((65, "g-buffer, depth prepass"))));
        assert_eq!(neighbours(NAMES, 200), (Some((82, "g-buffer, last")), None));
    }

    #[test]
    fn a_hint_names_the_neighbours_and_labels_a_guess_as_one() {
        let h = hint(NAMES, 67);
        assert!(h.starts_with("unnamed, between 66: g-buffer, first and 69: g-buffer, batch lod"), "{h}");
        assert!(h.contains("; guess: g-buffer, main geometry batch"), "{h}");
        // No guess kept for 70: neighbours only.
        assert!(!hint(NAMES, 70).contains("guess"));
        assert!(hint(&[], 5).eq("unnamed"));
    }

    #[test]
    fn hints_cover_only_the_ids_the_table_leaves_unnamed() {
        let h = hints(NAMES);
        assert_eq!(h.len(), 256 - NAMES.len());
        assert!(h.iter().any(|(k, _)| k == "phase 67"));
        assert!(!h.iter().any(|(k, _)| k == "phase 66"));
    }
}
