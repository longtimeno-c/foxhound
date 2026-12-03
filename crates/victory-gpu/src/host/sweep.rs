//! The once-a-second sweep of what nothing names any more (moved out of host.rs to keep that
//! file under the repository's size limit), and two switches for it under memory pressure
//! (docs/upstream-083.md, "The slow minutes").
//!
//! `VICTORY_SWEEP_ASIDE=1` (off by default): under memory pressure the sweep drops the spare
//! scratch chunks and the recycled exact copies at once, on the submitting thread, and each drop
//! is a kernel call that frees memory. In the log of 2026-12-02 (21:27, a 32 GB PC under pressure
//! for all of play) the slow sweeps stood that thread for 25 to 99 ms, of them 2 to 60 ms in the
//! first and 14 to 78 ms beside the second. With the switch both are retired, as all else the
//! sweep lets go is: the bury thread drops them once the submissions begun before have run, and
//! the memory comes back a frame or two later. And the windows of title memory nothing names are
//! looked for under their table's shared lock; the exclusive one, which every list that reads a
//! window waits for, is taken only if there are some.
//!
//! `VICTORY_SPARE_WARM_MB=<n>` (off by default: 0): the spare scratch chunks kept through memory
//! pressure. See [`spare_warm`].

use super::*;

/// `VICTORY_SWEEP_ASIDE=1` (off by default); see the module.
pub(crate) fn aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SWEEP_ASIDE").is_some_and(|v| v == "1"))
}

/// Once a second, before a submission starts: lets go of what nothing
/// names any more (copies of windows of title memory, staging buffers,
/// host copies of textures the title fills).
/// `VICTORY_SWEEP=0` keeps everything, as before.
///
/// `settle`: how long the submitting thread waited for the card to make a
/// moment with nothing in the air for it (`None`: it did not), told with
/// the parts' times when the two come to [`SWEEP_SLOW`] or more.
pub(super) fn sweep(settle: Option<std::time::Duration>) {
    let began = std::time::Instant::now();
    // The in-place probe and census, if asked for (`VICTORY_INPLACE_PROBE`).
    crate::inplace::tick();
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("VICTORY_SWEEP").is_none_or(|v| v != "0")) {
        return;
    }
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = now_ms();
    let last = LAST.load(Ordering::Relaxed);
    if now < last + 1000
        || LAST
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    let mut times = SweepTimes::new(began);
    #[cfg(feature = "diagnostics")]
    crate::book::check();
    crate::residency::refresh();
    times.part("residency refresh");
    let pressured = crate::residency::pressured();
    if pressured {
        // (Critically short of commit, all go whatever is set.)
        trim_spare_chunks(if spare_warm() == 0 || crate::residency::critical_commit() { 0 } else { spare_warm() });
        times.part("trims under pressure");
    }
    trim_idle_chunks();
    crate::list::trim_idle_lists();
    trim_idle_preludes();
    crate::lean::start_line();
    times.part("idle chunks, lists and preludes");
    let video_memory = host().and_then(|h| h.video_memory());
    if crate::asked_for!("VICTORY_BENCHMARK")
        && let Some([local_budget, local_use, shared_budget, shared_use]) = video_memory
    {
        let game_textures = crate::resource::KINDS[1].load(Ordering::Relaxed);
        let host_textures = crate::resource::HOST_TEXTURES[1].load(Ordering::Relaxed);
        tracing::info!(target: "victory_gpu::benchmark",
            frame = crate::frame::current(),
            local_budget_mib = local_budget >> 20, local_use_mib = local_use >> 20,
            shared_budget_mib = shared_budget >> 20, shared_use_mib = shared_use >> 20,
            game_textures_mib = game_textures >> 20,
            render_textures_mib = host_textures.saturating_sub(game_textures) >> 20,
            mapped_tiles_mib = crate::tiles::given_total() >> 20,
            texture_staging_mib = crate::texture::live_staging_bytes() >> 20,
            buffer_mirrors_mib = crate::shadow::live_span_bytes() >> 20,
            scratch_mib = ALIVE[4].load(Ordering::Relaxed) >> 20,
            pool_free_mib = crate::pool::texture_room() >> 20,
            "video memory sample");
    }
    crate::pool::room(video_memory);
    times.part("card memory and room");
    crate::pipeline::trim_library();
    times.part("pipeline library trim");
    crate::shadow::trim_exact_pool(pressured);
    times.part("recycled exact copies");
    crate::shadow::let_go_idle();
    times.part("idle copies of title memory");
    crate::texture::let_go_idle();
    times.part("idle textures");
    crate::resource::let_go_idle();
    times.part("idle resources");
    times.tell(settle, pressured);
}

/// (Ported from readmet3xt-lab/foxhound #322 by Kajcsi, from VIctory-NVIDIA
/// e90c7c88.) A sweep and its settle together this long or longer are told
/// in the log (at most one line in five seconds: the slowest since the last
/// line). Every build; it only reads the clock.
const SWEEP_SLOW: std::time::Duration = std::time::Duration::from_millis(25);

/// The parts of one [`sweep`] and how long each took.
struct SweepTimes {
    began: std::time::Instant,
    at: std::time::Instant,
    parts: Vec<(&'static str, std::time::Duration)>,
}

impl SweepTimes {
    fn new(began: std::time::Instant) -> Self {
        SweepTimes { began, at: std::time::Instant::now(), parts: Vec::with_capacity(8) }
    }

    fn part(&mut self, what: &'static str) {
        let now = std::time::Instant::now();
        self.parts.push((what, now - self.at));
        self.at = now;
    }

    /// Says in the log how long the sweep stood the submitting thread, if
    /// [`SWEEP_SLOW`] or more: at once when no line came in five seconds,
    /// else the slowest is kept for the next line.
    fn tell(self, settle: Option<std::time::Duration>, pressured: bool) {
        use std::time::Duration;
        static LINE: Mutex<SlowSweeps> = Mutex::new(SlowSweeps { at: None, held: None, count: 0 });
        let sweep = self.began.elapsed();
        let total = sweep + settle.unwrap_or_default();
        if total < SWEEP_SLOW {
            return;
        }
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        let parts: Vec<String> = self
            .parts
            .iter()
            .filter(|(_, d)| *d >= Duration::from_millis(1))
            .map(|(what, d)| format!("{what} {:.1}", ms(*d)))
            .collect();
        let this = SlowSweep { total, settle: settle.unwrap_or_default(), sweep, pressured, parts: parts.join(", ") };
        let mut line = LINE.lock().unwrap_or_else(|e| e.into_inner());
        line.count += 1;
        let slowest = match line.held.take() {
            Some(held) if held.total > this.total => held,
            _ => this,
        };
        if line.at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
            line.held = Some(slowest);
            return;
        }
        tracing::info!(
            total_ms = format_args!("{:.1}", ms(slowest.total)),
            settle_ms = format_args!("{:.1}", ms(slowest.settle)),
            sweep_ms = format_args!("{:.1}", ms(slowest.sweep)),
            pressured = slowest.pressured,
            slow_sweeps = line.count,
            parts = %slowest.parts,
            "a slow sweep: the submitting thread stood this long for it (the slowest since the last line; parts of 1 ms or more)"
        );
        line.at = Some(std::time::Instant::now());
        line.count = 0;
    }
}

/// See [`SweepTimes::tell`].
struct SlowSweeps {
    at: Option<std::time::Instant>,
    held: Option<SlowSweep>,
    count: u64,
}

struct SlowSweep {
    total: std::time::Duration,
    settle: std::time::Duration,
    sweep: std::time::Duration,
    pressured: bool,
    parts: String,
}

/// The bytes of spare scratch chunks kept while host memory is pressured
/// (`VICTORY_SPARE_WARM_MB`; unset or 0: none, as before; at most 4096).
/// What the lists in the air use comes back next frame and was made anew for
/// as long as the pressure held, each chunk a kernel allocation the list
/// threads wait for; a PC of 32 GB is under pressure for all of play. Upstream
/// keeps 128. (Upstream 0c552fd, readmet3xt-lab, after VIctory AMD eb7ca47 by
/// eikkapine, GPL-3.0, which found some 330 buffers made anew a second.)
fn spare_warm() -> u64 {
    static WARM: OnceLock<u64> = OnceLock::new();
    *WARM.get_or_init(|| {
        std::env::var("VICTORY_SPARE_WARM_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).map_or(0, |mb| mb.min(4096) << 20)
    })
}

/// Spare scratch chunks let go by the pressure trim since the start, and
/// their bytes.
static SPARE_PRESSURE_TRIMMED: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// With the frame line, every build: what the PC's memory being short has made anew or let go.
pub(super) fn line() {
    let [chunks, chunk_bytes] = [0, 1].map(|i| SPARE_PRESSURE_TRIMMED[i].load(Ordering::Relaxed));
    let [windows, window_bytes] = [0, 1].map(|i| crate::shadow::LET_GO[i].load(Ordering::Relaxed));
    tracing::info!(
        "memory pressure's trims (the PC's memory is short now: {}): {} list upload buffers made since the last such line as          the pool had none of the size (VICTORY_LIST_UPLOAD_FLOOR={}); since the start, {chunks} spare scratch chunks let go          under it ({} MB; VICTORY_SPARE_WARM_MB={}) and {windows} idle windows of title memory let go ({} MB);          VICTORY_SWEEP_ASIDE={}",
        crate::residency::pressured(),
        LIST_UPLOADS_MADE.swap(0, Ordering::Relaxed),
        u8::from(list_upload_pool_pressured() == LIST_UPLOAD_POOL_LIMIT),
        chunk_bytes >> 20,
        spare_warm() >> 20,
        window_bytes >> 20,
        u8::from(aside()),
    );
    tracing::info!(
        "slots with a newer view written beside theirs in one 4 KiB block, not over it, since the start: {} (made stale, unless \
         VICTORY_STALE_TEXTURES=apart); slots whose memory was away when their upload had run: {} (back in the texture queue with          VICTORY_FLIP_REQUEUE=1)",
        crate::descriptor::host::STALE_LEFT.load(Ordering::Relaxed),
        crate::descriptor::host::FLIP_AWAY.load(Ordering::Relaxed)
    );
    let kinds = crate::descriptor::host::NEUTRAL_KINDS.each_ref().map(|n| n.load(Ordering::Relaxed));
    let gone = crate::descriptor::host::GONE_NEUTRAL.each_ref().map(|n| n.load(Ordering::Relaxed));
    tracing::info!(
        "gray stand-ins given to slots since the start: {} of 2D views, {} of 1D, {} of 3D, {} of cubes (the last three with          VICTORY_NEUTRAL_ALL_KINDS=1); {} of them to slots streamed out, {} of those first in the queue when their memory came back          (VICTORY_GONE_NEUTRAL=1)",
        kinds[0],
        kinds[1],
        kinds[2],
        kinds[3],
        gone[0],
        gone[1]
    );
    let [late, ready] = crate::draw::SHOWN_LATE_TABLED.each_ref().map(|n| n.load(Ordering::Relaxed));
    tracing::info!(
        "slots new to a texture that draws read through tables too, since the start: {late} shown only after the texture pass's list, {ready} at once as it was on the card (VICTORY_SHOW_READY=1)"
    );
    if crate::resource::partly_clamp() {
        tracing::info!(
            "textures not all mapped yet that were shown from their first whole level since the start (VICTORY_PARTLY_CLAMP=1): {}",
            crate::draw::PARTLY_CLAMPED.load(Ordering::Relaxed)
        );
    }
}

/// Drops spare scratch chunks while host memory is pressured, the oldest
/// first, down to `keep` bytes.
fn trim_spare_chunks(keep: u64) {
    let freed = SPARE.lock().unwrap_or_else(|e| e.into_inner()).take_past(keep);
    if freed.is_empty() {
        return;
    }
    let count = freed.len() as u64;
    let bytes: u64 = freed.iter().map(|(_, s)| *s).sum();
    SPARE_PRESSURE_TRIMMED[0].fetch_add(count, Ordering::Relaxed);
    SPARE_PRESSURE_TRIMMED[1].fetch_add(bytes, Ordering::Relaxed);
    ALIVE[1].fetch_sub(count, Ordering::Relaxed);
    ALIVE[2].fetch_sub(bytes, Ordering::Relaxed);
    ALIVE[3].fetch_sub(count, Ordering::Relaxed);
    ALIVE[4].fetch_sub(bytes, Ordering::Relaxed);
    if aside() {
        retire_resources(freed.into_iter().map(|(c, _)| c.buffer).collect());
    } else {
        drop(freed);
    }
}
