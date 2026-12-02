//! The platform's acceleration-structure builder library, `XboxBvhBuilder.dll`: a class whose
//! methods take the D3D12 ray-tracing structures and record the library's own compute programs
//! into the title's list. With `VICTORY_BVH_STUB=1` (off by default) the title's imports of its
//! builds, copies, rehydrations and validations are bound to functions here that do nothing
//! ([`stub`]); otherwise it is bound as before.
//!
//! Upstream 467bbf6 (readmet3xt-lab; PR #418 by wellisrite), without upstream's census and
//! hardware ray-tracing handlers, which this tree does not have. Bound by the library's export
//! names only.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use victory_loader::{ImportResolver, Provenance, Resolution};
use victory_pe::ImportSymbol;

/// The library's file name.
pub const BUILDER_DLL: &str = "XboxBvhBuilder.dll";

/// Whether the library's builds, copies, rehydrations and validations are skipped
/// (`VICTORY_BVH_STUB=1`; off by default until drives show it; `0` or unset: they run): only while
/// nothing uses what they make, so not with the title's structure builder's programs
/// (`VICTORY_BVH_BUILDER=1`).
///
/// Why (PR #418 by wellisrite): with the builder's programs off, the work the library records is
/// dropped on the card anyway (the "a stage of the ray-tracing structure builder, which is off"
/// drops, some hundreds of dispatches a frame in busy scenes), while the library still allocates
/// upload memory and descriptors on the CPU for it: a report showed "Failed to allocate upload
/// buffer" at load on Series X with a 12 GB card and a null write in heavy scenes on Series S,
/// both gone with the calls skipped. The title's node memory is not built without the builder
/// either way, and the stand-in walk answers without it.
///
/// What may differ: a build asked for post-build information (compacted size) leaves it
/// unwritten, and a copy of a skipped build copies nothing. The first of each is logged once a
/// run, so a drive shows whether the title asks for them.
pub fn stub() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var_os("VICTORY_BVH_STUB").is_some_and(|v| v == "1");
        let builder = std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1");
        asked && !builder
    })
}

/// The exports skipped with [`stub`], by name: those that make or change a structure (not the
/// prebuild information, which the title sizes its memory by), and the two validations.
const STUBBED: [(&str, Stub); 8] = [
    (
        "?BuildRaytracingAccelerationStructure@XboxBvhBuilder@@QEAAXPEAUID3D12GraphicsCommandList4@@PEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@IPEBUD3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC@@@Z",
        Stub::Build,
    ),
    (
        "?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@QEAAXPEAUID3D12GraphicsCommandList6@@IPEBUD3D12XBOX_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_BATCHED_DESC2@@@Z",
        Stub::Batched,
    ),
    (
        "?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@QEAAXPEAUID3D12GraphicsCommandList4@@_K1W4D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE@@@Z",
        Stub::Copy,
    ),
    (
        "?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@QEAAJPEAUID3D12GraphicsCommandList8@@IPEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@PEB_K@Z",
        Stub::Rehydrate,
    ),
    (
        "?RehydrateRaytracingAccelerationStructureBatchedX@XboxBvhBuilder@@QEAAJPEAUID3D12GraphicsCommandList8@@IPEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@@Z",
        Stub::Rehydrate,
    ),
    (
        "?RehydrateRaytracingAccelerationStructureX@XboxBvhBuilder@@QEAAJPEAUID3D12Device11@@PEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@@Z",
        Stub::Rehydrate,
    ),
    (
        "?CpuValidateResultX@XboxBvhBuilder@@QEAAXPEAUID3D12GraphicsCommandList4@@PEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@@Z",
        Stub::Nothing,
    ),
    (
        "?ValidateRehydrateAccelerationStructureBuildDesc@XboxBvhBuilder@@QEAAJPEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@@Z",
        Stub::Valid,
    ),
];

/// The export the title sizes its structures' memory by: never skipped.
#[cfg(test)]
const PREBUILD: &str = "?GetRaytracingAccelerationStructurePrebuildInfo@XboxBvhBuilder@@QEAAXPEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS@@PEBUD3D12XBOX_XDXR_STREAM_DESC@@PEAUD3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO@@@Z";

/// What a skipped export does instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stub {
    /// Nothing; a request for post-build information is noted ([`stub_build`]).
    Build,
    /// Nothing.
    Batched,
    /// Nothing; noted ([`stub_copy`]).
    Copy,
    /// `S_OK`.
    Rehydrate,
    /// Nothing.
    Nothing,
    /// `S_OK`.
    Valid,
}

/// Calls skipped since the start: builds (both kinds), copies, rehydrations, validations.
static SKIPPED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Calls skipped, for a line: builds, copies, rehydrations, validations.
pub fn skipped() -> [u64; 4] {
    SKIPPED.each_ref().map(|n| n.load(Relaxed))
}

/// Our function for a skipped export, if `name` is one.
fn stub_for(name: &str) -> Option<usize> {
    let (_, kind) = STUBBED.iter().find(|(n, _)| *n == name)?;
    let ours = match kind {
        Stub::Build => stub_build as *const () as usize,
        Stub::Batched => stub_batched as *const () as usize,
        Stub::Copy => stub_copy as *const () as usize,
        Stub::Rehydrate => stub_rehydrate as *const () as usize,
        Stub::Nothing => stub_nothing as *const () as usize,
        Stub::Valid => stub_valid as *const () as usize,
    };
    tracing::info!(name, "acceleration-structure builder: skipped (VICTORY_BVH_STUB=1; its structures are not used)");
    Some(ours)
}

/// The first call of a kind skipped is logged, then one in every 65,536, with the count.
fn skip(kind: usize) -> Option<u64> {
    let n = SKIPPED[kind].fetch_add(1, Relaxed) + 1;
    (n == 1 || n.is_multiple_of(65536)).then_some(n)
}

/// A `T` read from `at` through the kernel (`ReadProcessMemory`), which fails where nothing can be
/// read instead of faulting: the title's pointers are followed only this way.
fn read<T: Copy>(at: u64) -> Option<T> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if at == 0 {
        return None;
    }
    let mut value = std::mem::MaybeUninit::<T>::uninit();
    // SAFETY: the kernel copies at most `size_of::<T>()` bytes into `value` and fails where there
    // is nothing to read; `T` is plain data (words).
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), at as *const _, value.as_mut_ptr().cast(), std::mem::size_of::<T>(), std::ptr::null_mut())
    };
    // SAFETY: filled whole by a read that succeeded.
    (ok != 0).then(|| unsafe { value.assume_init() })
}

/// The first `n` dwords at `at`, for the log.
fn words(at: *const c_void, n: usize) -> String {
    if at.is_null() {
        return "null".into();
    }
    (0..n)
        .map(|i| read::<u32>(at as u64 + 4 * i as u64).map_or_else(|| "????????".to_owned(), |w| format!("{w:08x}")))
        .collect::<Vec<_>>()
        .join(" ")
}

extern "system" fn stub_build(_this: *mut c_void, _list: *mut c_void, desc: *const c_void, posts: u32, post: *const c_void) {
    static ASKED: std::sync::Once = std::sync::Once::new();
    if posts > 0 {
        // `D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC`: where, and which. The
        // build description's first word is its destination.
        ASKED.call_once(|| {
            let dest = read::<u64>(desc as u64).unwrap_or(0);
            tracing::warn!(
                posts,
                dest = format_args!("{dest:#x}"),
                first = %words(post, 4),
                "acceleration-structure builder: a skipped build asked for post-build information, which is left unwritten (VICTORY_BVH_STUB; once a run)"
            );
        });
    }
    if let Some(n) = skip(0) {
        tracing::info!(n, "acceleration-structure builder: builds skipped (VICTORY_BVH_STUB)");
    }
}

extern "system" fn stub_batched(_this: *mut c_void, _list: *mut c_void, _count: u32, _descs: *const c_void) {
    if let Some(n) = skip(0) {
        tracing::info!(n, "acceleration-structure builder: builds skipped (VICTORY_BVH_STUB)");
    }
}

extern "system" fn stub_copy(_this: *mut c_void, _list: *mut c_void, dest: u64, source: u64, mode: u32) {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        tracing::warn!(
            dest = format_args!("{dest:#x}"),
            source = format_args!("{source:#x}"),
            mode,
            "acceleration-structure builder: a copy of a skipped build copies nothing (VICTORY_BVH_STUB; once a run)"
        );
    });
    if let Some(n) = skip(1) {
        tracing::info!(n, "acceleration-structure builder: copies skipped (VICTORY_BVH_STUB)");
    }
}

extern "system" fn stub_rehydrate(_this: *mut c_void, _a: *mut c_void, _b: u64, _c: *const c_void, _d: *const c_void) -> i32 {
    if let Some(n) = skip(2) {
        tracing::info!(n, "acceleration-structure builder: rehydrations skipped (VICTORY_BVH_STUB)");
    }
    0
}

extern "system" fn stub_nothing(_this: *mut c_void, _list: *mut c_void, _desc: *const c_void) {
    if let Some(n) = skip(3) {
        tracing::info!(n, "acceleration-structure builder: validations skipped (VICTORY_BVH_STUB)");
    }
}

extern "system" fn stub_valid(_this: *mut c_void, _desc: *const c_void) -> i32 {
    if let Some(n) = skip(3) {
        tracing::info!(n, "acceleration-structure builder: validations skipped (VICTORY_BVH_STUB)");
    }
    0
}

/// Binds the title's imports of [`BUILDER_DLL`]'s builds and their kin to ones that do nothing
/// with [`stub`]; otherwise binds as `inner` does.
pub struct Interpose<'a> {
    pub inner: &'a dyn ImportResolver,
}

impl ImportResolver for Interpose<'_> {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        let found = self.inner.resolve(dll, symbol);
        if !dll.eq_ignore_ascii_case(BUILDER_DLL) || !stub() {
            return found;
        }
        if let (Resolution::Found { .. }, ImportSymbol::Name { name, .. }) = (&found, symbol)
            && let Some(ours) = stub_for(name)
        {
            return Resolution::Found { address: ours, provenance: Provenance::Hle };
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skipped exports: every name once, the prebuild information not among them (the title
    /// sizes its memory by it), each with its kind.
    #[test]
    fn the_skipped_exports_are_the_builds_copies_rehydrations_and_validations() {
        let names: Vec<&str> = STUBBED.iter().map(|(n, _)| *n).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
        assert!(!names.contains(&PREBUILD), "the prebuild information stays the library's");
        assert_eq!(STUBBED.iter().filter(|(_, k)| *k == Stub::Rehydrate).count(), 3);
        assert_eq!(STUBBED.iter().filter(|(_, k)| *k == Stub::Copy).count(), 1);
        assert!(names.iter().all(|n| n.contains("@XboxBvhBuilder@@")));
    }
}
