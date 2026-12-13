//! `VIGILANTE_MUTE=1` (off by default): this process's sound is set to zero, for a run nobody listens to (a
//! Server/Online server, a headless run). The title still makes its sound; the host's audio session for this
//! process is muted and its volume put to 0, through Windows' Core Audio, so nothing comes out of the speakers and the
//! volume mixer shows the process at 0. A session is made when the title first opens its output, so the setting is
//! made again every few seconds (also after the default device changes).

/// Whether `VIGILANTE_MUTE=1` (or `true`) was set.
pub fn enabled() -> bool {
    crate::headless::flag_on(std::env::var("VIGILANTE_MUTE").ok().as_deref())
}

/// Starts the muting, once, if asked for. Call at start, before the title's threads exist.
#[cfg(windows)]
pub fn start() {
    if !enabled() {
        return;
    }
    let _ = std::thread::Builder::new().name("vg-mute".into()).spawn(run);
}

#[cfg(not(windows))]
pub fn start() {}

#[cfg(windows)]
fn run() {
    use std::time::Duration;
    use windows::Win32::Media::Audio::{
        IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};

    // SAFETY: COM is started for this thread only; every object made here lives and is used on it.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let (mut said, mut muted) = (false, false);
        loop {
            let done = (|| -> windows::core::Result<()> {
                let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
                let volume = manager.GetSimpleAudioVolume(None, 0)?;
                volume.SetMasterVolume(0.0, std::ptr::null())?;
                volume.SetMute(true, std::ptr::null())?;
                Ok(())
            })();
            match done {
                Ok(()) if !muted => {
                    muted = true;
                    tracing::info!("mute: VIGILANTE_MUTE=1: this process's sound is muted and its volume is 0");
                }
                Ok(()) => {}
                Err(e) if !said && !muted => {
                    said = true;
                    tracing::warn!("mute: VIGILANTE_MUTE=1: the sound could not be muted yet ({e}); it is tried again every few seconds");
                }
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}
