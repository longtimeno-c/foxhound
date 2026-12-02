//! How long between the sweeps made behind flights ([`super::late_free_present`]):
//! `VICTORY_SWEEP_EVERY_MS` (1,500 when unset, as before). After the sweep
//! cadence of Leila patch 0007 (tshadofr/Leila).
//!
//! Each such sweep settles everything in the air first. Leila measured that
//! frame at 36 to 82 ms instead of about 31 on an RTX 5070 Ti: at every 1.5 s,
//! the 0.7 frames a second over 50 ms that made the prison stutter; without
//! sweeps, none (p99 60 -> 39 ms). So with a value over 1,500 the sweeps come
//! that often while memory is not pressed, and every 1.5 s while it is: the
//! PC's memory under the residency thresholds ([`crate::residency::pressured`])
//! or the card's use (less the texture pool's free part) at the line textures
//! are made up to ([`crate::resource::room_line`]). Textures are held back for
//! room then, and the sweep is what lets idle ones go. Looked at twice a
//! second. Leila's default is 15,000; foxhound keeps 1,500 until it is
//! measured with the game (docs/leila-ports.md).

use super::*;

/// What a sweep comes every while memory is pressed, and the default.
const PRESSED_MS: u64 = 1500;

/// The milliseconds between sweeps behind flights for `host`.
pub(super) fn every_ms(host: &Host) -> u64 {
    static EVERY: OnceLock<u64> = OnceLock::new();
    let every = *EVERY.get_or_init(|| {
        std::env::var("VICTORY_SWEEP_EVERY_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(PRESSED_MS)
    });
    if every <= PRESSED_MS {
        return every;
    }
    static LOOKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static PRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    let now = now_ms();
    if now >= LOOKED.load(Ordering::Relaxed) + 500 {
        LOOKED.store(now, Ordering::Relaxed);
        // The sweep refreshed the PC's memory state; with fewer sweeps it is
        // refreshed here.
        crate::residency::refresh();
        let card = host.video_memory().is_none_or(|[budget, used, ..]| {
            used.saturating_sub(crate::pool::texture_room()) >= crate::resource::room_line(budget)
        });
        let pressed = crate::residency::pressured() || card;
        if PRESSED.swap(pressed, Ordering::Relaxed) != pressed {
            tracing::info!(
                pressed,
                every_ms = if pressed { PRESSED_MS } else { every },
                "sweeps behind flights (VICTORY_SWEEP_EVERY_MS)"
            );
        }
    }
    if PRESSED.load(Ordering::Relaxed) { PRESSED_MS } else { every }
}
