use super::*;

fn sp(q: u8, s: f64, e: f64) -> Sp {
    Sp { q, s, e }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn union_counts_overlap_once() {
    // Graphics 0..10 and compute 5..15 (ms): 20 of work, 15 of busy.
    let mut v = vec![(0.0, 10.0), (5.0, 15.0)];
    assert!(close(union_len(&mut v), 15.0));
    // Contained, touching and apart; unsorted input.
    let mut v = vec![(20.0, 30.0), (0.0, 10.0), (2.0, 4.0), (10.0, 12.0)];
    assert!(close(union_len(&mut v), 22.0));
    // Empty and reversed spans count nothing.
    let mut v = vec![(5.0, 5.0), (7.0, 3.0)];
    assert!(close(union_len(&mut v), 0.0));
    assert!(close(union_len(&mut []), 0.0));
}

#[test]
fn a_frame_is_busy_inside_idle_and_idle_at_the_head() {
    // A 40 ms frame; graphics 2..30 ms, compute 20..35 ms (overlapping graphics 20..30).
    let spans = [sp(0, 0.002, 0.030), sp(1, 0.020, 0.035)];
    let (frames, carry) = frame_stats(&spans, &[0.0, 0.040]);
    assert!(carry.is_empty());
    let f = frames[0];
    assert!(close(f.frame_ms, 40.0));
    assert!(close(f.busy_ms, 33.0), "{f:?}");
    assert!(close(f.queue_ms[0], 28.0) && close(f.queue_ms[1], 15.0));
    assert!(close(f.gap_head_ms, 2.0) && close(f.gap_in_ms, 0.0));
    // Busy, the idle between lists and the idle at the head are not the whole frame: the tail after the last list
    // (5 ms) is the rest.
    assert!(close(f.frame_ms - f.busy_ms - f.gap_in_ms - f.gap_head_ms, 5.0));
}

#[test]
fn the_gap_between_lists_is_not_busy() {
    let spans = [sp(0, 0.002, 0.010), sp(0, 0.020, 0.030)];
    let (frames, _) = frame_stats(&spans, &[0.0, 0.040]);
    let f = frames[0];
    assert!(close(f.busy_ms, 18.0));
    assert!(close(f.gap_in_ms, 10.0));
    assert!(close(f.gap_head_ms, 2.0));
}

#[test]
fn a_frame_with_no_list_is_all_idle_at_the_head() {
    let (frames, _) = frame_stats(&[], &[0.0, 0.040, 0.080]);
    assert_eq!(frames.len(), 2);
    assert!(close(frames[1].busy_ms, 0.0) && close(frames[1].gap_head_ms, 40.0));
}

#[test]
fn spans_are_cut_at_the_frame_and_the_window() {
    // One list over the bound of two frames; one past the last bound is carried from it; one before the first is dropped.
    let spans = [sp(0, 0.030, 0.050), sp(0, 0.075, 0.090), sp(0, -0.010, -0.005)];
    let (frames, carry) = frame_stats(&spans, &[0.0, 0.040, 0.080]);
    assert!(close(frames[0].busy_ms, 10.0), "{:?}", frames[0]);
    assert!(close(frames[1].busy_ms, 10.0 + 5.0), "{:?}", frames[1]);
    assert_eq!(carry, vec![sp(0, 0.080, 0.090)]);
    // The total busy of the window plus the carried part is every span's length (30 ms + the part before 0 dropped).
    let all: f64 = frames.iter().map(|f| f.busy_ms).sum::<f64>() + carry.iter().map(|c| (c.e - c.s) * 1000.0).sum::<f64>();
    assert!(close(all, 20.0 + 15.0));
}

#[test]
fn the_verdict_follows_its_thresholds() {
    let v = |busy: f64, wait: f64, work: f64| verdict(VerdictIn { frame_ms: 40.0, busy_ms: busy, wait_ms: wait, work_ms: work });
    // 36 of 40 ms is exactly 90%: GPU-bound, whatever else the threads do.
    assert_eq!(v(36.0, 20.0, 30.0), Verdict::GpuBound);
    assert_eq!(v(35.9, 0.0, 0.0), Verdict::Mixed);
    // Under 90%: waiting in the cap or Present for 20% of the frame is pacing, before submit work.
    assert_eq!(v(30.0, 8.0, 30.0), Verdict::PacingBound);
    assert_eq!(v(30.0, 7.9, 24.0), Verdict::CpuBound);
    assert_eq!(v(30.0, 7.9, 23.9), Verdict::Mixed);
    assert_eq!(verdict(VerdictIn::default()), Verdict::NoData);
    // The user's heavy spot: 34.2 of 37.7 ms in lists is 90.7%.
    assert_eq!(verdict(VerdictIn { frame_ms: 37.7, busy_ms: 34.2, wait_ms: 3.5, work_ms: 10.0 }), Verdict::GpuBound);
}

#[test]
fn the_pressure_levels() {
    let gb = 1u64 << 30;
    let p = |used: f64, growth: u64, dropped: bool| pressure((used * gb as f64) as u64, 10 * gb, growth, dropped).0;
    assert_eq!(p(7.9, 0, false), Pressure::Ok);
    assert_eq!(p(8.0, 0, false), Pressure::High);
    assert_eq!(p(9.19, 0, false), Pressure::High);
    assert_eq!(p(9.25, 0, false), Pressure::Critical);
    // The shared memory growing, or the budget lowered, is critical at any use.
    assert_eq!(p(2.0, NONLOCAL_GROWTH - 1, false), Pressure::Ok);
    assert_eq!(p(2.0, NONLOCAL_GROWTH, false), Pressure::Critical);
    assert_eq!(p(2.0, 0, true), Pressure::Critical);
    assert_eq!(pressure(5 * gb, 0, 0, false), (Pressure::Ok, 0));
    let (level, why) = pressure(9 * gb, 10 * gb, NONLOCAL_GROWTH, false);
    assert_eq!((level, why), (Pressure::Critical, WHY_USAGE | WHY_NONLOCAL));
}

#[test]
fn the_tracker_sees_growth_and_budget_drops() {
    let mb = 1u64 << 20;
    let mut t = VramTracker::default();
    for i in 0..5 {
        assert_eq!(t.step(10_000 * mb, 300 * mb + i * 10 * mb), (i * 10 * mb, false));
    }
    // 150 MB more in a second.
    assert_eq!(t.step(10_000 * mb, 490 * mb).0, 190 * mb);
    // The system lowers the budget by 500 MB: held for DROP_HOLD looks.
    assert!(t.step(9_500 * mb, 490 * mb).1);
    for _ in 0..DROP_HOLD - 1 {
        assert!(t.step(9_500 * mb, 490 * mb).1);
    }
    assert!(!t.step(9_500 * mb, 490 * mb).1);
    // Growth is over a window: old growth leaves it.
    let mut t = VramTracker::default();
    t.step(1, 0);
    t.step(1, 400 * mb);
    for _ in 0..GROWTH_SECONDS {
        t.step(1, 400 * mb);
    }
    assert_eq!(t.step(1, 400 * mb).0, 0);
}

#[test]
fn an_interval_is_divided_by_its_own_frames() {
    // 26 frames of 37.7 ms with 34.2 ms busy: the sums divided by 26 give the frame, not by the second's 25 or 27.
    let busy_sum = 34.2 * 26.0;
    assert!(close(per_frame(busy_sum, 26), 34.2));
    assert!(close(per_frame(busy_sum, 25), 35.568));
    assert_eq!(per_frame(5.0, 0), 0.0);
    // Counters that only rise: the increase; a counter that went back counts from 0.
    assert_eq!(increase(150, 100), 50);
    assert_eq!(increase(30, 100), 30);
    // Frames of a window from its bounds: a window of n+1 bounds is n frames, each its own time.
    let (frames, _) = frame_stats(&[sp(0, 0.001, 0.030), sp(0, 0.041, 0.070)], &[0.0, 0.040, 0.080]);
    assert_eq!(frames.len(), 2);
    let busy = per_frame(frames.iter().map(|f| f.busy_ms).sum(), frames.len() as u32);
    assert!(close(busy, (29.0 + 29.0) / 2.0));
}

#[test]
fn cpu_figures() {
    // 6.2 cores of 16 logical is 38.75%; 1 s is 10_000_000 units of 100 ns.
    let (cores, pct) = cpu_share(62_000_000, 10_000_000, 16);
    assert!(close(cores, 6.2) && close(pct, 38.75));
    assert_eq!(cpu_share(1, 0, 16), (0.0, 0.0));
    // The system times: kernel includes idle.
    assert!(close(system_load(600, 800, 200), 40.0));
    assert!(close(system_load(0, 0, 0), 0.0));
    assert!(close(system_load(2000, 800, 200), 0.0));
}

#[test]
fn percentile_is_nearest_rank() {
    let mut v: Vec<f64> = (1..=100).map(f64::from).collect();
    assert_eq!(percentile(&mut v, 0.99), 99.0);
    assert_eq!(percentile(&mut v, 1.0), 100.0);
    assert_eq!(percentile(&mut [3.0, 1.0, 2.0], 0.5), 2.0);
    assert_eq!(percentile(&mut [], 0.99), 0.0);
}

#[cfg(windows)]
#[test]
fn the_counters_of_this_process_read() {
    let t0 = os::process_time().expect("process times");
    // Spend a little CPU.
    let mut x = 0u64;
    for i in 0..30_000_000u64 {
        x = x.wrapping_add(i * i);
    }
    assert!(x != 1);
    assert!(os::process_time().unwrap() >= t0);
    let [ws, private, faults] = os::process_memory().expect("process memory");
    assert!(ws > (1 << 20) && private > (1 << 20) && faults > 0, "{ws} {private} {faults}");
    let [idle, kernel, user] = os::system_time().expect("system times");
    assert!(kernel > idle && user > 0);
    assert!(os::logical() >= 1);
    // The system counters' layout: AvailablePages (offset 44) against what GlobalMemoryStatusEx says.
    let [pages, reads, ios] = os::system_paging().expect("system paging");
    let status = crate::memguard::memory_status().expect("memory status");
    let avail = pages * 4096;
    let said = status.ullAvailPhys;
    assert!(avail.abs_diff(said) < said / 4 + (512 << 20), "{avail} vs {said}");
    assert!(reads >= ios, "page reads {reads} are at least the read operations {ios}");
}

fn full_snapshot() -> Snapshot {
    Snapshot {
        gpu: Some(GpuNow {
            frames: 26,
            window_ms: 980.2,
            frame_ms: 37.7,
            busy_ms: 31.2,
            queue_ms: [30.1, 2.4],
            overlap_ms: 1.3,
            gap_in_ms: 2.1,
            gap_head_ms: 3.5,
            busy_pct: 82.8,
            busy_pct_min: 71.0,
            busy_pct_max: 92.0,
            p99_frame_ms: 140.2,
            p99_busy_ms: 120.0,
            busy_ms_min: 20.0,
            busy_ms_max: 36.0,
        }),
        verdict: Some(Verdict::PacingBound),
        cpu: CpuNow {
            cores: 6.2,
            pct: 41.0,
            system_pct: 55.0,
            logical: 16,
            top: vec![("vg-submit-relay".into(), 188.0), ("render".into(), 99.0), ("thread 4242 @x.dll+0x10".into(), 40.0)],
        },
        ram: RamNow {
            working_set: 14 << 30,
            private: 15 << 30,
            total: 32 << 30,
            avail: 9 << 30,
            commit: 20 << 30,
            commit_limit: 40 << 30,
            faults_s: 12345.0,
            hard_s: 3.0,
            pools_pc: 3 << 30,
        },
        vram: Some(VramNow {
            local: [10_240 << 20, 9_900 << 20, 0, 0],
            nonlocal: [16_000 << 20, 400 << 20, 0, 0],
            target: 9_600 << 20,
            gate: 8_192 << 20,
            growth: 200 << 20,
            level: Some(Pressure::Critical),
            why: WHY_USAGE | WHY_NONLOCAL,
            streamed: 5 << 30,
            over_target: 3,
            trimmed: 4,
            past_target: 1,
            own_heap: 0,
        }),
        queued_pct: 88.0,
        work_ms: 9.0,
        wait_ms: 20.0,
    }
}

#[test]
fn the_panel_rows_fit_the_panel() {
    // The panel is 30 columns: a label and its value must not meet, at any level, with the widest values.
    let snap = full_snapshot();
    for level in [2, 3] {
        let (top, mem) = rows_from(&snap, level);
        assert!(top.len() >= 3 && mem.len() >= 2);
        for r in top.iter().chain(&mem) {
            let width = vg_core::i18n::display_width(&r.label) + vg_core::i18n::display_width(&r.value);
            assert!(width < 30, "level {level}: {:?} {:?} is {width} wide", r.label, r.value);
        }
    }
    let (top, mem) = rows_from(&snap, 2);
    let text: Vec<String> = top.iter().chain(&mem).map(|r| format!("{} {}", r.label, r.value)).collect();
    assert!(text.iter().any(|t| t.starts_with("GPU busy 31.2/37.7 ms 83%")), "{text:?}");
    assert!(text.iter().any(|t| t.contains("pacing/vsync-bound")));
    assert!(text.iter().any(|t| t.starts_with("VRAM 9.7/10.0 GB 97% CRITICAL")), "{text:?}");
}

#[test]
fn the_log_line_is_key_value_words_without_nan() {
    let mut snap = full_snapshot();
    let s = Second {
        frames: 26,
        frame_ms: 37.7,
        draws: 7000.0,
        lock_ms: 0.1,
        card_wait_ms: 20.0,
        cap_ms: 0.0,
        present_ms: 3.0,
        prepare_ms: 4.0,
        queued_pct: f64::NAN,
    };
    let l = line(&snap, &s);
    assert!(l.starts_with("readings (VIGILANTE_READINGS=1) frames=26 "));
    for key in ["gpu_busy_pct=82.8", "verdict=pacing_bound", "old_queued_pct=88.0", "cpu_pct=41.0", "cpu_top=vg-submit-relay:188;render:99;thread_4242_@x.dll+0x10:40", "pressure=critical", "why=usage+nonlocal_growth", "copy_busy_ms=na", "gpu_frames=26"] {
        assert!(l.contains(key), "{key} is not in {l}");
    }
    snap.queued_pct = f64::NAN;
    let l2 = line(&snap, &s);
    assert!(l2.contains(" old_queued_pct=na "), "{l2}");
    assert!(!l.contains("NaN") && !l.contains("inf"));
    // Every word after the first is key=value.
    assert!(l.split(' ').skip(2).all(|w| w.contains('=')), "{l}");
}
