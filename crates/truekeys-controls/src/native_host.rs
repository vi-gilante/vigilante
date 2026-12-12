//! Native (Linux) host support of upstream TrueKeys is not ported; stub for its callers.

/// Whether a key code is a mouse button sent as a key on a native host: never here.
pub fn mouse_key(_code: u32) -> bool {
    false
}
