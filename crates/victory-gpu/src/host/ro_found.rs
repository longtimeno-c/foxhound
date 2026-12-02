//! The compare's look at memory with a read-only GPU protection (`VICTORY_GPU_RO_CHECK`,
//! `VICTORY_GPU_RO_GUARD`; [`crate::shadow::gpu_ro_skip`]). Upstream a22f620, 20ee694 and 1cbf91b
//! (readmet3xt-lab).

use std::sync::atomic::Ordering;

use super::{CardPlan, torn};

impl CardPlan {
    /// With `VICTORY_GPU_RO_CHECK=1`: a warning for each piece the compare
    /// found changed that overlaps title memory with a read-only GPU
    /// protection (shaders should not have written it, so leaving such
    /// memory out of declared writes would lose nothing).
    ///
    /// With `VICTORY_GPU_RO_GUARD=1` (and the skip): the same look at the
    /// ranges it kept whole, and a changed piece in read-only memory turns
    /// the skip off for the run (`shadow::gpu_ro_guard_trip`, one warning).
    pub(super) fn gpu_readonly_found(&self, differs: &[u32]) {
        if !crate::shadow::gpu_ro_looked_at() {
            return;
        }
        let checking = crate::shadow::gpu_ro_check();
        static WARNED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for r in self.ranges.iter().filter(|r| !r.picked && r.compared) {
            let (base, len) = r.shadow.span();
            for p in 0..r.span.pieces {
                if !differs.get((r.at + p) as usize).is_some_and(|&d| torn::flagged(d)) {
                    continue;
                }
                let (from, to) = r.shadow.card_piece(&r.span, p);
                let at = base + from as u64;
                let n = (to - from) as u64;
                if crate::shadow::overlaps_gpu_readonly(at, n) {
                    if !checking {
                        // Only a piece wholly in read-only memory trips the guard (only a range kept
                        // whole declares one); a straddling piece is counted.
                        if !crate::shadow::within_gpu_readonly(at, n) {
                            crate::shadow::gpu_ro_guard_straddle();
                            continue;
                        }
                        if crate::shadow::gpu_ro_guard_trip() {
                            tracing::warn!(
                                piece = format_args!("{at:#x}..{:#x}", at + n),
                                declared = format_args!("{:#x}..{:#x}", r.declared.0, r.declared.1),
                                copy = format_args!("{base:#x}+{len:#x}"),
                                "VICTORY_GPU_RO_GUARD: a range kept whole changed in memory with a read-only GPU protection: \
                                 the skip of such memory is off for the rest of the run"
                            );
                        }
                        return;
                    }
                    let hit = WARNED.fetch_add(1, Ordering::Relaxed) + 1;
                    if hit <= 16 || hit.is_power_of_two() {
                        tracing::warn!(
                            hit,
                            piece = format_args!("{at:#x}..{:#x}", at + n),
                            declared = format_args!("{:#x}..{:#x}", r.declared.0, r.declared.1),
                            copy = format_args!("{base:#x}+{len:#x}"),
                            "VICTORY_GPU_RO_CHECK: the compare found changed bytes in memory with a read-only GPU protection"
                        );
                    }
                }
            }
        }
    }
}
