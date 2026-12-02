//! Tests of host.rs (list_upload_tests), moved out of it whole to keep that file under the repository's size limit.

use super::{LIST_UPLOAD_POOL, LIST_UPLOAD_POOL_LIMIT, give_list_uploads, take_list_upload};
use windows::core::Interface;

#[test]
fn list_upload_pool_recycles_sole_refs_and_respects_budget() {
    let Some(host) = super::host() else { return };
    // Clear any leftover entries from other tests in this process.
    {
        let mut pool = LIST_UPLOAD_POOL.lock().unwrap_or_else(|e| e.into_inner());
        pool.0.clear();
        pool.1 = 0;
    }
    // Sole reference returns to pool and is recycled for matching size/kind.
    let u = take_list_upload(host, 200 << 10, false).expect("list upload");
    assert_eq!(u.size, 256 << 10);
    let raw = u.buffer.as_raw();
    give_list_uploads(vec![u]);
    let recycled = take_list_upload(host, 200 << 10, false).expect("recycled upload");
    assert_eq!(recycled.buffer.as_raw(), raw);
    drop(recycled);

    // Extra reference prevents recycling so shared mappings cannot be aliased.
    let held = take_list_upload(host, 512 << 10, true).expect("shared list upload");
    let held_raw = held.buffer.as_raw();
    let extra = held.buffer.clone();
    give_list_uploads(vec![held]);
    {
        let pool = LIST_UPLOAD_POOL.lock().unwrap_or_else(|e| e.into_inner());
        assert!(pool.0.iter().all(|x| x.buffer.as_raw() != held_raw));
    }
    drop(extra);

    // Returning buffers beyond LIST_UPLOAD_POOL_LIMIT stays bounded.
    let mut many = Vec::new();
    for _ in 0..5 {
        many.push(take_list_upload(host, LIST_UPLOAD_MAX_TEST, false).expect("16 MiB upload"));
    }
    give_list_uploads(many);
    {
        let mut pool = LIST_UPLOAD_POOL.lock().unwrap_or_else(|e| e.into_inner());
        assert!(pool.1 <= LIST_UPLOAD_POOL_LIMIT);
        pool.0.clear();
        pool.1 = 0;
    }
}

const LIST_UPLOAD_MAX_TEST: u64 = 16 << 20;
