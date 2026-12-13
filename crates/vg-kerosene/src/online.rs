//! The seam the online mod (`vg-online`) plugs into: the game-side script (`shim/bridge.cpp`)
//! asks this driver what to do and tells it where the local player is. Kerosene's menu is not
//! needed for it.

use std::sync::OnceLock;

/// What the online mod gives the script that runs inside the game.
pub trait Driver: Send + Sync {
    /// 0 off, 1 client, 2 server.
    fn role(&self) -> i32;
    /// The next command for the game (`TIME 12 0`, `WEATHER rain`, ...), if one waits.
    fn poll(&self) -> Option<String>;
    /// A line the game side has for the layer: where the local player is and what it does (client), a hit
    /// on a remote body, or a figure of the crowd (server).
    fn emit(&self, line: &str);
}

static DRIVER: OnceLock<&'static dyn Driver> = OnceLock::new();

/// Sets the driver, once. False if one was set already.
pub fn set_driver(driver: &'static dyn Driver) -> bool {
    DRIVER.set(driver).is_ok()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn driver() -> Option<&'static dyn Driver> {
    DRIVER.get().copied()
}
