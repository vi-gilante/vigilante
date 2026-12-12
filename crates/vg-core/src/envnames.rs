//! The environment variables' names: every variable of ours is `VIGILANTE_X`. (The names `LARP_X` of
//! versions before 3.0.0 are not read any more.)

/// The prefix of every variable.
pub const NEW: &str = "VIGILANTE_";

/// Whether `name` is one of ours.
pub fn is_ours(name: &str) -> bool {
    name.starts_with(NEW)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_vigilante_names_are_ours() {
        assert!(is_ours("VIGILANTE_A") && !is_ours("LARP_A") && !is_ours("PATH"));
    }
}
