//! The environment variables' names: `VIGILANTE_X`, read by the code as it is. `LARP_X` (the name before
//! 2.0.0) is still accepted for a while: [`adopt_legacy`] copies each `LARP_X` of the process environment
//! to `VIGILANTE_X` when that one is not set, so old scripts, shortcuts and testers keep working; the new
//! name wins when both are set. Drop it one release after the one that ships it.

/// The prefix of every variable.
pub const NEW: &str = "VIGILANTE_";
/// The older prefix, accepted for old scripts and profiles.
pub const LEGACY: &str = "LARP_";

/// `LARP_X` as `VIGILANTE_X`; any other name as it is. (Old profiles name their variables so.)
pub fn new_name(name: &str) -> String {
    match name.strip_prefix(LEGACY) {
        Some(rest) => format!("{NEW}{rest}"),
        None => name.to_owned(),
    }
}

/// Whether `name` is one of ours, in either spelling.
pub fn is_ours(name: &str) -> bool {
    name.starts_with(NEW) || name.starts_with(LEGACY)
}

/// The `(old name, new name, value)` copies to make for the variables in `vars`: one for each `LARP_X`
/// whose `VIGILANTE_X` is not among them.
pub fn legacy_copies(vars: impl IntoIterator<Item = (String, String)>) -> Vec<(String, String, String)> {
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let mut out: Vec<(String, String, String)> = vars
        .iter()
        .filter(|(k, _)| k.len() > LEGACY.len() && k.starts_with(LEGACY))
        .map(|(k, v)| (k.clone(), new_name(k), v.clone()))
        .filter(|(_, new, _)| !vars.iter().any(|(k, _)| k == new))
        .collect();
    out.sort();
    out
}

/// Copies every `LARP_X` in the process environment to `VIGILANTE_X` where that is not set, and returns
/// the old names it found (the caller logs them once the log is up). Call it first thing in `main`,
/// before any other thread exists.
pub fn adopt_legacy() -> Vec<String> {
    let vars = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
    let copies = legacy_copies(vars);
    for (_, new, v) in &copies {
        // SAFETY: called at the start of `main`, while the process has one thread.
        unsafe { std::env::set_var(new, v) };
    }
    copies.into_iter().map(|(old, _, _)| old).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_names_become_new_and_others_are_left() {
        assert_eq!(new_name("LARP_SKIP_INTRO"), "VIGILANTE_SKIP_INTRO");
        assert_eq!(new_name("VIGILANTE_SKIP_INTRO"), "VIGILANTE_SKIP_INTRO");
        assert_eq!(new_name("RUST_LOG"), "RUST_LOG");
        assert!(is_ours("LARP_A") && is_ours("VIGILANTE_A") && !is_ours("PATH"));
    }

    #[test]
    fn an_old_name_is_copied_only_where_the_new_one_is_not_set() {
        let s = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let copies = legacy_copies([
            s("LARP_A", "1"),
            s("LARP_B", "old"),
            s("VIGILANTE_B", "new"),
            s("LARP_E", ""),
            s("LARP_", "1"),
            s("VIGILANTE_C", "1"),
            s("PATH", "x"),
        ]);
        assert_eq!(
            copies,
            vec![
                ("LARP_A".to_owned(), "VIGILANTE_A".to_owned(), "1".to_owned()),
                ("LARP_E".to_owned(), "VIGILANTE_E".to_owned(), String::new()),
            ]
        );
    }
}
