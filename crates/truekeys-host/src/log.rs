//! Status messages (hooks in or out, settings read), into the layer's own log at debug level.
//! VIgilante's replacement for the upstream module: TrueKeys opens no log file of its own.

pub fn line(args: core::fmt::Arguments<'_>) {
    tracing::debug!(target: "truekeys", "{args}");
}
