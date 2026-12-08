//! Status messages (hooks in or out, settings read), into the layer's own log: [`info`] for what a
//! bug report needs, [`line`] (debug level) for the rest.
//! VIgilante's replacement for the upstream module: TrueKeys opens no log file of its own.

pub fn line(args: core::fmt::Arguments<'_>) {
    tracing::debug!(target: "truekeys", "{args}");
}

pub fn info(args: core::fmt::Arguments<'_>) {
    tracing::info!(target: "truekeys", "{args}");
}
