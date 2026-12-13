//! The client side: connects to the server, shows the waiting line at the top until it has
//! answered (as the shader compile does), sends where the player is, and gives the game what the
//! server sends. The title is not held while it waits. A link that ends, or says nothing for a few
//! seconds, is made again by itself (the waiting line shows meanwhile); the net graph
//! ([`crate::netgraph`]) gets the ping from the half-second ping of the link.

use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vg_gpu::overlay::{Band, Panel, Row, Span, Tone};

use crate::netgraph;
use crate::proto::{ToClient, ToServer};

/// How often the link is pinged.
const PING_EVERY: Duration = Duration::from_millis(500);
/// A ping unanswered for this long is lost.
const PING_LOST: Duration = Duration::from_secs(3);
/// A link that sends nothing (the server answers each ping) for this long is dead.
const SILENT: Duration = Duration::from_secs(6);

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

/// The pings sent and not yet answered: (number, when).
type Pings = Arc<Mutex<VecDeque<(u32, Instant)>>>;

/// One connected session: what the server sends goes to the game until the connection ends.
fn session(stream: &TcpStream, name: &str, addr: SocketAddr, step: &mut u64) -> Outcome {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut out = stream;
    let hello = ToServer::Hello { name: name.to_owned() }.line();
    if out.write_all(hello.as_bytes()).is_err() {
        return Outcome::Lost;
    }
    netgraph::bytes_out(hello.len());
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
            // The server answers each ping, twice a second: a link that says nothing for a few seconds is dead.
            let _ = stream.set_read_timeout(Some(SILENT));
            netgraph::connected(true);
            netgraph::set_self(id);
            let alive = Arc::new(AtomicBool::new(true));
            let pings: Pings = Arc::default();
            if let Ok(mut writer) = stream.try_clone() {
                let alive = Arc::clone(&alive);
                let pings = Arc::clone(&pings);
                let _ = std::thread::Builder::new().name("vg-online-pos".into()).spawn(move || {
                    let (mut seq, mut last_ping) = (0u32, Instant::now() - PING_EVERY);
                    // What the game side has (its position and state, hits): checked, then sent. The ping goes
                    // from here too, on a clock of its own: the game's script can wait (a loading screen) and the
                    // link is still alive.
                    while alive.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(25));
                        for text in crate::game().take_out() {
                            let Some(msg) = ToServer::parse(&text) else { continue };
                            let bytes = msg.line();
                            if writer.write_all(bytes.as_bytes()).is_err() {
                                return;
                            }
                            netgraph::bytes_out(bytes.len());
                        }
                        if last_ping.elapsed() >= PING_EVERY {
                            last_ping = Instant::now();
                            seq = seq.wrapping_add(1);
                            {
                                let mut p = pings.lock().unwrap_or_else(|e| e.into_inner());
                                while p.front().is_some_and(|(_, at)| at.elapsed() >= PING_LOST) {
                                    p.pop_front();
                                    netgraph::ping_lost();
                                }
                                p.push_back((seq, Instant::now()));
                            }
                            let bytes = ToServer::Ping { seq, rtt: netgraph::last_rtt() }.line();
                            if writer.write_all(bytes.as_bytes()).is_err() {
                                return;
                            }
                            netgraph::bytes_out(bytes.len());
                        }
                    }
                });
            }
            let mut puppets = HashSet::new();
            line.clear();
            loop {
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(n) => netgraph::bytes_in(n),
                    Err(e) => {
                        if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
                            tracing::warn!("online: the server said nothing for {} s; the link is made again", SILENT.as_secs());
                        }
                        break;
                    }
                }
                if let Some(msg) = ToClient::parse(&line) {
                    match &msg {
                        ToClient::Peer { id, .. } => {
                            puppets.insert(*id);
                        }
                        ToClient::Gone(id) => {
                            puppets.remove(id);
                        }
                        ToClient::Pong(seq) => {
                            let mut p = pings.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(at) = p.iter().position(|(s, _)| s == seq) {
                                // Older ones that never came are lost.
                                for _ in 0..at {
                                    p.pop_front();
                                    netgraph::ping_lost();
                                }
                                if let Some((_, sent)) = p.pop_front() {
                                    netgraph::pong(sent.elapsed().as_secs_f32() * 1000.0);
                                }
                            }
                        }
                        ToClient::Rtts(list) => netgraph::set_peers(list.clone()),
                        _ => {}
                    }
                    if let Some(cmd) = msg.for_game() {
                        if cmd.starts_with("ENT ") {
                            netgraph::entry();
                        }
                        crate::game().push(cmd);
                    }
                }
                line.clear();
            }
            alive.store(false, Ordering::Relaxed);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            netgraph::connected(false);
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
    netgraph::start(true);
    let _ = std::thread::Builder::new().name("vg-online-client".into()).spawn(move || {
        let mut step = 0u64;
        let mut full = false;
        let mut was_connected = false;
        loop {
            vg_gpu::overlay::show_at_top(panel(step, full));
            if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
                if was_connected {
                    tracing::info!("online: connecting again to {addr}");
                }
                match session(&stream, &name, addr, &mut step) {
                    Outcome::Lost => {
                        full = false;
                        was_connected = true;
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
