//! The samples counted by place, and the report made of them.

use std::collections::HashMap;

use super::modules::{Kind, Module};

/// No module (generated code, or a library unloaded since).
pub(super) const NOWHERE: u16 = u16::MAX;
/// Functions of ours kept above the innermost frame.
pub(super) const CALLERS: usize = 4;
/// Thread groups a report says (the submit thread is said besides).
const GROUPS: usize = 6;
/// Places named for a group's running and waiting samples.
const TOP_RUNNING: usize = 10;
const TOP_WAITING: usize = 5;
/// Offsets in the title are put together in blocks of this size (its functions are not read).
const TITLE_BLOCK: u32 = 0x100;

/// How a walk ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum End {
    /// At the title's code.
    Title,
    /// With functions of ours.
    Enough,
    /// Nowhere: the thread's start, a stack deeper than the copy, code without a module.
    #[default]
    Lost,
}

/// Where a sample was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Stack {
    /// The executing instruction's module and the offset in it: exact in this executable, the
    /// title and closed modules, the function's start in every other.
    pub module: u16,
    pub rva: u32,
    /// Starts of the functions of ours above, innermost first (0: none).
    pub callers: [u32; CALLERS],
    /// The place in the title that led here (`NOWHERE`: the walk reached none).
    pub title: u16,
    pub title_rva: u32,
    pub end: End,
    /// The call, in this executable, made by the second function of ours above (0: none).
    pub site: u32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ThreadLine {
    pub id: u32,
    pub group: String,
    /// Processor time over the interval.
    pub ms: f64,
    pub submitter: bool,
}

/// Everything an interval gave.
#[derive(Default)]
pub(super) struct Tally {
    /// By thread id: samples on a processor, and samples of busy threads off it.
    pub running: HashMap<(u32, Stack), u32>,
    pub waiting: HashMap<(u32, Stack), u32>,
    pub threads: Vec<ThreadLine>,
    pub seconds: f64,
    pub frames: u64,
    pub rounds: u64,
    /// Processor time of the sampling thread itself.
    pub own_ms: f64,
    /// Time threads were held stopped, all together.
    pub stopped_ms: f64,
}

/// The kinds of place a sample is in.
pub(super) const PLACES: [&str; 7] =
    ["vigilante.exe", "the title", "ntdll/kernel", "d3d12/dxgi", "NVIDIA driver", "other", "no module"];

/// A module's place in [`PLACES`].
pub(super) fn place(module: Option<(&str, Kind)>) -> usize {
    let Some((name, kind)) = module else { return 6 };
    let name = name.to_ascii_lowercase();
    match kind {
        Kind::Ours => 0,
        Kind::Title => 1,
        Kind::Named => 2,
        _ if name.starts_with("d3d12") || name.starts_with("dxgi") || name.starts_with("dstorage") => 3,
        _ if name.starts_with("nv") => 4,
        _ => 5,
    }
}

/// Names a function: the module's index and the offset.
pub(super) type Namer<'a> = dyn FnMut(usize, u32) -> Option<String> + 'a;

fn short(module: &str) -> &str {
    module.strip_suffix(".dll").or_else(|| module.strip_suffix(".DLL")).unwrap_or(module)
}

/// A function of ours.
fn ours(modules: &[Module], rva: u32, name: &mut Namer) -> String {
    let at = modules.iter().position(|m| m.kind == Kind::Ours);
    at.and_then(|m| name(m, rva)).unwrap_or_else(|| format!("vigilante+{rva:#x}"))
}

fn title_at(modules: &[Module], module: u16, rva: u32) -> String {
    let name = modules.get(usize::from(module)).map_or("", |m| m.name.as_str());
    let block = rva / TITLE_BLOCK * TITLE_BLOCK;
    if name.starts_with("larp-image") {
        format!("title+{block:#x}")
    } else {
        format!("title:{}+{block:#x}", short(name))
    }
}

/// The function a sample is in.
fn leaf(modules: &[Module], s: &Stack, name: &mut Namer) -> String {
    let index = usize::from(s.module);
    let Some(m) = modules.get(index) else {
        return "no module".to_owned();
    };
    match m.kind {
        Kind::Title => title_at(modules, s.module, s.rva),
        Kind::Ours => ours(modules, s.rva, name),
        Kind::Named => match name(index, s.rva) {
            Some(f) => format!("{}!{f}", short(&m.name)),
            None => format!("{}+{:#x}", short(&m.name), s.rva),
        },
        Kind::Plain | Kind::Closed => format!("{}+{:#x}", short(&m.name), s.rva),
    }
}

/// The function and what led to it: `callers` functions of ours at most, then the title's place.
pub(super) fn chain(modules: &[Module], s: &Stack, callers: usize, name: &mut Namer) -> String {
    let own = modules.get(usize::from(s.module)).is_some_and(|m| m.kind == Kind::Ours);
    let mut parts = vec![leaf(modules, s, name)];
    // Running work inside our own code is named by itself; a call into a library or a wait, by who
    // asked.
    let callers = if own && callers == 1 { 0 } else { callers };
    for &c in s.callers.iter().take(callers).filter(|c| **c != 0) {
        let f = ours(modules, c, name);
        if parts.last() != Some(&f) {
            parts.push(f);
        }
    }
    if s.title != NOWHERE && !(own && callers == 0) {
        parts.push(title_at(modules, s.title, s.title_rva));
    }
    parts.join(" <- ")
}

/// The `most` largest of `shares` as percent of `total`.
fn top(shares: HashMap<String, f64>, total: f64, most: usize) -> String {
    let mut rows: Vec<(String, f64)> = shares.into_iter().collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows.iter()
        .take(most)
        .map(|(what, v)| format!("{what} {:.0}%", 100.0 * v / total.max(1e-9)))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Tally {
    /// The report's lines. Running samples are weighted by their thread's processor time, so a
    /// busy thread counts for more than one that ran now and then.
    pub(super) fn lines(&self, modules: &[Module], name: &mut Namer) -> Vec<String> {
        let seconds = self.seconds.max(1e-3);
        let frames = self.frames.max(1) as f64;
        let mut out = vec![format!(
            "cpu sample: {:.1} s, {} frames, {} looks; the sampler used {:.1}% of a core and held threads {:.1} ms a second in all",
            self.seconds,
            self.frames,
            self.rounds,
            self.own_ms / seconds / 10.0,
            self.stopped_ms / seconds
        )];
        let thread: HashMap<u32, &ThreadLine> = self.threads.iter().map(|t| (t.id, t)).collect();
        let mut samples: HashMap<u32, u32> = HashMap::new();
        for ((id, _), n) in &self.running {
            *samples.entry(*id).or_default() += n;
        }
        #[derive(Default)]
        struct Group {
            ms: f64,
            threads: usize,
            submit: bool,
        }
        let mut groups: HashMap<&str, Group> = HashMap::new();
        for t in self.threads.iter().filter(|t| t.ms > 0.0) {
            let g = groups.entry(&t.group).or_default();
            g.ms += t.ms;
            g.threads += 1;
            g.submit |= t.submitter;
        }
        let mut order: Vec<(&str, Group)> = groups.into_iter().collect();
        order.sort_by(|a, b| b.1.ms.total_cmp(&a.1.ms).then_with(|| a.0.cmp(b.0)));
        for (rank, (group, g)) in order.iter().enumerate() {
            if rank >= GROUPS && !g.submit {
                continue;
            }
            let mine = |id: u32| thread.get(&id).is_some_and(|t| t.group == *group);
            let (mut places, mut functions) = ([0.0f64; 7], HashMap::new());
            let (mut count, mut weight) = (0u64, 0.0f64);
            for ((id, s), n) in self.running.iter().filter(|((id, _), _)| mine(*id)) {
                let ms = thread[id].ms / f64::from(samples[id].max(1)) * f64::from(*n);
                count += u64::from(*n);
                weight += ms;
                places[place(modules.get(usize::from(s.module)).map(|m| (m.name.as_str(), m.kind)))] += ms;
                *functions.entry(chain(modules, s, 1, name)).or_insert(0.0) += ms;
            }
            out.push(format!(
                "cpu sample [{group}]: {} threads, {:.1} ms CPU a frame ({:.0}% of a core)",
                g.threads,
                g.ms / frames,
                g.ms / seconds / 10.0
            ));
            if count > 0 {
                let split: Vec<String> = PLACES
                    .iter()
                    .zip(places)
                    .filter(|p| p.1 > 0.0)
                    .map(|(p, ms)| format!("{p} {:.0}%", 100.0 * ms / weight.max(1e-9)))
                    .collect();
                out.push(format!(
                    "cpu sample [{group}] running ({count}): {}; top: {}",
                    split.join(", "),
                    top(functions, weight, TOP_RUNNING)
                ));
            }
            let (mut waits, mut waited) = (HashMap::new(), 0u64);
            for ((_, s), n) in self.waiting.iter().filter(|((id, _), _)| mine(*id)) {
                waited += u64::from(*n);
                *waits.entry(chain(modules, s, 3, name)).or_insert(0.0) += f64::from(*n);
            }
            if waited > 0 {
                out.push(format!("cpu sample [{group}] waiting ({waited}): {}", top(waits, waited as f64, TOP_WAITING)));
            }
        }
        out
    }
}
