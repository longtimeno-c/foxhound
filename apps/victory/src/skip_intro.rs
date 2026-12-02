//! Which Bink DLL `VICTORY_SKIP_INTRO` knows (`victory_hle::bink`): the
//! wrappers read the movie structure of the DLL shipped with the retail
//! build, so another DLL is left alone. Its length and the start of its
//! BLAKE3 hash, as the image cache names it (`victory-image-<hash>.dll`).

use std::path::Path;

/// The title's Bink DLL.
const DLL: &str = "Bink2Scarlett.dll";
/// The stock DLL's length in bytes.
const STOCK_LEN: usize = 255_488;
/// The start of the stock DLL's BLAKE3 hash.
const STOCK_HASH: &str = "cb71456919aada87";

/// Whether `bytes` are the stock Bink DLL.
fn is_stock(bytes: &[u8]) -> bool {
    bytes.len() == STOCK_LEN && blake3::hash(bytes).to_hex().starts_with(STOCK_HASH)
}

/// Whether the Bink DLL in `title_dir` is the stock one (read only when
/// the switch is on).
pub(super) fn stock_in(title_dir: &Path) -> bool {
    victory_loader::file_in(title_dir, DLL)
        .and_then(|p| std::fs::read(p).ok())
        .is_some_and(|b| is_stock(&b))
}

#[cfg(test)]
mod tests {
    #[test]
    fn another_dll_is_not_stock() {
        assert!(!super::is_stock(&[]));
        assert!(!super::is_stock(&vec![0; super::STOCK_LEN]));
        assert!(!super::stock_in(std::path::Path::new("no such folder")));
    }
}
