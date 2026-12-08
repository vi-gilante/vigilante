//! The NVIDIA driver of the card the game runs on: what the PLAY page says when
//! it is older than the 621 series. Advice only; LAUNCH is never held back.

use larp_gpu::adapters::{Adapter, NVIDIA, NVIDIA_COMPILER_OOM, nvidia_driver};

/// The oldest driver that is not warned about, as NVIDIA numbers it (621.00).
pub const WANTED: u32 = 62100;
/// NVIDIA's own page; the launcher only opens it.
pub const PAGE: &str = "https://www.nvidia.com/en-us/drivers/";

#[derive(Debug, PartialEq)]
pub struct Warning {
    pub title: String,
    pub detail: &'static str,
}

/// `None` for another make, a new enough driver, or a version that cannot be read.
pub fn warning(card: Option<&Adapter>) -> Option<Warning> {
    let card = card.filter(|c| c.vendor == NVIDIA)?;
    let n = nvidia_driver(card.driver?)?;
    if n >= WANTED {
        return None;
    }
    let title = format!("NVIDIA driver {}.{:02}: 621 or newer is recommended for better compatibility", n / 100, n % 100);
    let detail = if NVIDIA_COMPILER_OOM.contains(&n) {
        "Series 616 to 620 has a known shader compiler problem. An update resets the shader heap; the launcher offers it again."
    } else {
        "A driver update resets the shader heap setting; the launcher's heap warning then offers to restore it."
    };
    Some(Warning { title, detail })
}

#[cfg(test)]
mod tests {
    use larp_gpu::adapters::Kind;

    use super::*;

    /// An NVIDIA card with Windows driver version 32.0.`c`.`d`.
    fn card(c: u64, d: u64) -> Adapter {
        Adapter { driver: Some((32u64 << 48) | (c << 16) | d), ..Adapter::new("NVIDIA GeForce RTX 4070", NVIDIA, Kind::Hardware) }
    }

    #[test]
    fn older_than_621_is_warned_with_its_number() {
        assert_eq!(warning(Some(&card(16, 2147))), None, "621.47");
        assert_eq!(warning(Some(&card(16, 2100))), None, "621.00");
        let w = warning(Some(&card(16, 2099))).unwrap();
        assert!(w.title.starts_with("NVIDIA driver 620.99:") && w.detail.contains("616 to 620"), "{w:?}");
        assert!(warning(Some(&card(16, 1600))).unwrap().detail.contains("616 to 620"), "616.00");
        let w = warning(Some(&card(16, 1599))).unwrap();
        assert!(w.title.starts_with("NVIDIA driver 615.99:") && !w.detail.contains("616"), "{w:?}");
        assert!(warning(Some(&card(15, 6636))).unwrap().title.contains("566.36"));
        assert!(w.detail.contains("shader heap"));
    }

    #[test]
    fn nothing_for_another_make_or_an_unread_version() {
        assert_eq!(warning(None), None);
        assert_eq!(warning(Some(&Adapter { vendor: 0x1002, ..card(15, 6636) })), None);
        assert_eq!(warning(Some(&Adapter { driver: None, ..card(15, 6636) })), None);
        assert_eq!(warning(Some(&Adapter { driver: Some(0), ..card(15, 6636) })), None);
    }
}
