//! The environment variables' two names: `VIGILANTE_X` (the name from 2.0.0 on) and `LARP_X` (the older
//! one, still read). The code keeps reading `LARP_X`; at startup [`alias_to_legacy`] copies every
//! `VIGILANTE_X` to `LARP_X`, so either name works and the new one wins when both are set. Profiles
//! and the launcher keep the new name ([`new_name`]).

/// The new prefix.
pub const NEW: &str = "VIGILANTE_";
/// The older prefix, still read.
pub const LEGACY: &str = "LARP_";

/// `LARP_X` as `VIGILANTE_X`; any other name as it is.
pub fn new_name(name: &str) -> String {
    match name.strip_prefix(LEGACY) {
        Some(rest) => format!("{NEW}{rest}"),
        None => name.to_owned(),
    }
}

/// `VIGILANTE_X` as `LARP_X`; any other name as it is.
pub fn legacy_name(name: &str) -> String {
    match name.strip_prefix(NEW) {
        Some(rest) => format!("{LEGACY}{rest}"),
        None => name.to_owned(),
    }
}

/// Whether `name` is one of ours, in either spelling.
pub fn is_ours(name: &str) -> bool {
    name.starts_with(NEW) || name.starts_with(LEGACY)
}

/// The `(legacy name, value)` pairs to set for the variables in `vars`: one for each `VIGILANTE_X`
/// with a value (an empty one is not a setting).
pub fn legacy_pairs(vars: impl IntoIterator<Item = (String, String)>) -> Vec<(String, String)> {
    vars.into_iter()
        .filter(|(k, v)| k.len() > NEW.len() && k.starts_with(NEW) && !v.trim().is_empty())
        .map(|(k, v)| (legacy_name(&k), v))
        .collect()
}

/// Copies every `VIGILANTE_X` in the process environment to `LARP_X`, over what is there. Call it
/// first thing in `main`, before any other thread exists.
pub fn alias_to_legacy() {
    let vars = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
    for (k, v) in legacy_pairs(vars) {
        // SAFETY: called at the start of `main`, while the process has one thread.
        unsafe { std::env::set_var(k, v) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways_and_others_are_left() {
        assert_eq!(new_name("LARP_SKIP_INTRO"), "VIGILANTE_SKIP_INTRO");
        assert_eq!(new_name("VIGILANTE_SKIP_INTRO"), "VIGILANTE_SKIP_INTRO");
        assert_eq!(new_name("RUST_LOG"), "RUST_LOG");
        assert_eq!(legacy_name("VIGILANTE_SKIP_INTRO"), "LARP_SKIP_INTRO");
        assert_eq!(legacy_name("LARP_X"), "LARP_X");
        assert!(is_ours("LARP_A") && is_ours("VIGILANTE_A") && !is_ours("PATH"));
    }

    #[test]
    fn only_new_names_with_a_value_are_aliased() {
        let pairs = legacy_pairs([
            ("VIGILANTE_A".to_owned(), "1".to_owned()),
            ("VIGILANTE_B".to_owned(), "  ".to_owned()),
            ("VIGILANTE_".to_owned(), "1".to_owned()),
            ("LARP_C".to_owned(), "1".to_owned()),
            ("PATH".to_owned(), "x".to_owned()),
        ]);
        assert_eq!(pairs, vec![("LARP_A".to_owned(), "1".to_owned())]);
    }
}
