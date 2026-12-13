//! The client side: connects to the server, shows the waiting line at the top until it has
//! answered (as the shader compile does), sends where the player is, and gives the game what the
//! server sends. The title is not held while it waits.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use vg_gpu::overlay::{Band, Panel, Row, Span, Tone};

use crate::proto::{ToClient, ToServer};

pub(crate) fn dots(step: u64) -> &'static str {
    ["", ".", "..", "..."][(step % 4) as usize]
}

fn panel(step: u64, full: bool) -> Panel {
    let title = vg_core::i18n::text(if full { "overlay.server_full" } else { "overlay.waiting_server" });
    let title_w = vg_core::i18n::display_width(&title) as u16;
    Panel {
        columns: title_w + 1 + 3 + 4,
        rows: vec![Row {
            band: Band::Plain,
            spans: vec![
                Span { column: 0, text: title.into(), tone: Tone::Text },
                Span { column: title_w + 1, text: dots(step).into(), tone: Tone::Value },
            ],
        }],
    }
}

/// One connected session: what the server sends goes to the game until the connection ends.
fn session(stream: &TcpStream, name: &str, addr: SocketAddr, step: &mut u64) -> Outcome {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut out = stream;
    if out.write_all(ToServer::Hello { name: name.to_owned() }.line().as_bytes()).is_err() {
        return Outcome::Lost;
    }
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return Outcome::Lost;
    }
    match ToClient::parse(&line) {
        Some(ToClient::Welcome { id, max }) => {
            vg_gpu::overlay::hide_top();
            tracing::info!("online: connected to {addr} as player {id} of {max}");
            *step = 0;
            let _ = stream.set_read_timeout(None);
            let alive = Arc::new(AtomicBool::new(true));
            if let Ok(mut writer) = stream.try_clone() {
                let alive = Arc::clone(&alive);
                let _ = std::thread::Builder::new().name("vg-online-pos".into()).spawn(move || {
                    // What the game side has (its position and state, hits): checked, then sent.
                    while alive.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(25));
                        for text in crate::game().take_out() {
                            let Some(msg) = ToServer::parse(&text) else { continue };
                            if writer.write_all(msg.line().as_bytes()).is_err() {
                                return;
                            }
                        }
                    }
                });
            }
            let mut puppets = HashSet::new();
            line.clear();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                if let Some(msg) = ToClient::parse(&line) {
                    match &msg {
                        ToClient::Peer { id, .. } => {
                            puppets.insert(*id);
                        }
                        ToClient::Gone(id) => {
                            puppets.remove(id);
                        }
                        _ => {}
                    }
                    if let Some(cmd) = msg.for_game() {
                        crate::game().push(cmd);
                    }
                }
                line.clear();
            }
            alive.store(false, Ordering::Relaxed);
            for id in puppets {
                crate::game().push(format!("DROP {id}"));
            }
            crate::game().push("ENTCLEAR".into());
            Outcome::Lost
        }
        Some(ToClient::Full) => Outcome::Full,
        _ => {
            tracing::warn!("online: {addr} answered something else than this layer's hello: {:?}", line.trim());
            Outcome::Other
        }
    }
}

enum Outcome {
    Lost,
    Full,
    Other,
}

pub fn run(addr: SocketAddr, name: String) {
    tracing::info!("online: this instance is a client of {addr} (a waiting line at the top until the server has answered)");
    let _ = std::thread::Builder::new().name("vg-online-client".into()).spawn(move || {
        let mut step = 0u64;
        let mut full = false;
        loop {
            vg_gpu::overlay::show_at_top(panel(step, full));
            if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
                match session(&stream, &name, addr, &mut step) {
                    Outcome::Lost => {
                        full = false;
                        tracing::warn!("online: the connection to {addr} ended; waiting to connect again");
                    }
                    Outcome::Full => {
                        if !full {
                            tracing::warn!("online: {addr} is full");
                        }
                        full = true;
                    }
                    Outcome::Other => std::thread::sleep(Duration::from_secs(5)),
                }
            }
            for _ in 0..2 {
                std::thread::sleep(Duration::from_millis(500));
                step += 1;
                vg_gpu::overlay::show_at_top(panel(step, full));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dots_go_round() {
        let all: Vec<_> = (0..5).map(dots).collect();
        assert_eq!(all, ["", ".", "..", "...", ""]);
    }
}
