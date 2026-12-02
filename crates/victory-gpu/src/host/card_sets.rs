//! A submission's copies in the card's memory matched by address sets (`VICTORY_CARD_SETS`,
//! [`card_sets`]). Upstream 4b1b8da (readmet3xt-lab).

use super::AddressHash;

/// A set of addresses (of copies, of buffers) with [`AddressHash`]: the membership tests of a
/// submission's copies in one look each, where a scan of the list was one per pair (some
/// thousands of copies a submission).
pub(super) type AddressSet = std::collections::HashSet<usize, std::hash::BuildHasherDefault<AddressHash>>;

/// Whether a submission's copies in the card's memory are matched by address sets
/// ([`AddressSet`], [`not_among`]) instead of scans of the lists (`VICTORY_CARD_SETS=1`; off by
/// default: the scans, as before). Upstream 4b1b8da (readmet3xt-lab, after the idea of SandBar
/// 904002031), unswitched there: the same copies are kept in the same order, so the same lists are
/// recorded; per submission some thousands of copies were scanned against some thousands, about
/// 48 submissions a frame, on the submitting thread. Read once.
pub(super) fn card_sets() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CARD_SETS").is_some_and(|v| v == "1"))
}

/// The items of `items` whose key (`key`) is not among `listed`, in their order: what
/// `items.filter(|i| !listed.any(|l| l == key(i)))` gives, in one pass over each.
pub(super) fn not_among<T>(items: impl Iterator<Item = T>, listed: impl Iterator<Item = usize>, key: impl Fn(&T) -> usize) -> Vec<T> {
    let listed: AddressSet = listed.collect();
    items.filter(|i| !listed.contains(&key(i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scan it replaces.
    fn not_among_by_scan(items: &[(usize, u32)], listed: &[usize]) -> Vec<(usize, u32)> {
        items.iter().filter(|i| !listed.contains(&i.0)).copied().collect()
    }

    /// A small generator of mixed inputs: repeats, overlaps, addresses 16 apart as copies' are.
    fn mixed(seed: u64, n: usize, spread: usize) -> Vec<usize> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                0x1_0000_0000 + ((x >> 33) as usize % spread) * 16
            })
            .collect()
    }

    #[test]
    fn not_among_gives_what_the_scan_gave_in_the_same_order() {
        for (seed, n, m, spread) in [(1, 0, 5, 10), (2, 7, 0, 10), (3, 50, 50, 40), (4, 300, 120, 200), (5, 1000, 1000, 5000)] {
            let items: Vec<(usize, u32)> = mixed(seed, n, spread).into_iter().enumerate().map(|(k, a)| (a, k as u32)).collect();
            let listed = mixed(seed + 100, m, spread);
            let by_set = not_among(items.iter().copied(), listed.iter().copied(), |i| i.0);
            assert_eq!(by_set, not_among_by_scan(&items, &listed), "seed {seed}");
        }
    }

    #[test]
    fn an_address_set_inserts_once() {
        let mut s = AddressSet::default();
        assert!(s.insert(0x1000));
        assert!(!s.insert(0x1000));
        assert!(s.contains(&0x1000) && !s.contains(&0x1010));
    }

    /// A bench by hand (`cargo test -p victory-gpu --lib address_set_tests::bench -- --ignored
    /// --nocapture`): a submission's sizes, the scan against the set.
    #[test]
    #[ignore]
    fn bench_not_among_against_the_scan() {
        for n in [256usize, 2048, 8192] {
            let items: Vec<(usize, u32)> = mixed(7, n, n * 4).into_iter().enumerate().map(|(k, a)| (a, k as u32)).collect();
            let listed = mixed(8, n, n * 4);
            let t0 = std::time::Instant::now();
            let a = not_among_by_scan(&items, &listed);
            let scan = t0.elapsed();
            let t1 = std::time::Instant::now();
            let b = not_among(items.iter().copied(), listed.iter().copied(), |i| i.0);
            let set = t1.elapsed();
            assert_eq!(a, b);
            println!("{n} copies each: scan {scan:?}, set {set:?}");
        }
    }
}
