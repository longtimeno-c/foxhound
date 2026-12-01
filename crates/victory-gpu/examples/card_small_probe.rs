//! Small title buffers' copies in the PC's memory or in the card's
//! (`VICTORY_CARD_BUFFERS_MIN_KB`, docs/card-buffers.md), compared on this PC's card without
//! the title. Per buffer of 64 KiB the layer has either one buffer in the PC's memory that the
//! card reads over the bus, or that and a second one in the card's memory that what changed
//! is copied to before each submission. This measures:
//!
//! - making the buffers: CPU time per buffer and card memory taken (a buffer of 48 bytes, the
//!   hashes of such a copy, too);
//! - each "frame": the CPU writing what changed (the same for both), recording one copy per
//!   changed run up to the card's side and the card's time for them (the card side's cost);
//! - the card reading every buffer whole once, from the PC's memory and from its own (copies
//!   into a buffer of its own; shaders' scattered loads over the bus are slower than this).
//!
//! Arguments: buffers (4096), frames (60), changed buffers a frame in % (10), runs per changed
//! buffer (8), bytes per run (256), vendor id in hex (10de).
//!
//!     cargo run --release -p victory-gpu --example card_small_probe -- 4096 60 10 8 256
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Interface;

const SIZE: u64 = 64 << 10;

fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_PROPERTIES, size: u64, state: D3D12_RESOURCE_STATES) -> windows::core::Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if heap.Type == D3D12_HEAP_TYPE_READBACK { D3D12_RESOURCE_FLAG_NONE } else { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS },
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)? };
    made.ok_or_else(windows::core::Error::empty)
}

/// As `Host::shared_buffer`: write-back system memory the card reads and writes.
fn pc_heap() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    }
}

fn card_heap() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }
}

fn local_used(adapter: &IDXGIAdapter3) -> u64 {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: a plain query.
    let _ = unsafe { adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) };
    info.CurrentUsage
}

/// A small random number source, the same every run.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n.max(1)
    }
}

fn main() -> windows::core::Result<()> {
    let arg = |i: usize, default: u64| std::env::args().nth(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(default);
    let (n, frames, percent, runs, run_bytes) = (arg(1, 4096).max(1), arg(2, 60).max(1), arg(3, 10).min(100), arg(4, 8).max(1), arg(5, 256).clamp(4, SIZE));
    let vendor = std::env::args().nth(6).and_then(|v| u32::from_str_radix(&v, 16).ok()).unwrap_or(0x10de);
    // SAFETY: plain creation, queries, copies inside the buffers, and writes inside mappings.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let mut adapter = None;
        for i in 0.. {
            let Ok(a) = factory.EnumAdapters1(i) else { break };
            let d = a.GetDesc1()?;
            if d.VendorId == vendor && adapter.is_none() {
                println!("adapter {i}: {}", String::from_utf16_lossy(&d.Description).trim_end_matches('\0'));
                adapter = Some(a);
            }
        }
        let Some(adapter) = adapter else {
            println!("no adapter of vendor {vendor:x}");
            return Ok(());
        };
        let adapter3: IDXGIAdapter3 = adapter.cast()?;
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?;
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let event = CreateEventW(None, false, false, None)?;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
        list.Close()?;
        let mut value = 0u64;
        let mut wait = || -> windows::core::Result<()> {
            value += 1;
            queue.Signal(&fence, value)?;
            fence.SetEventOnCompletion(value, event)?;
            WaitForSingleObject(event, 20_000);
            Ok(())
        };

        println!("{n} buffers of 64 KiB, {frames} frames, {percent}% of them changed a frame in {runs} runs of {run_bytes} bytes");
        // Making them.
        let used = local_used(&adapter3);
        let began = std::time::Instant::now();
        let mut pc = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let b = buffer(&device, pc_heap(), SIZE, D3D12_RESOURCE_STATE_COMMON)?;
            let mut data = std::ptr::null_mut();
            b.Map(0, None, Some(&mut data))?;
            std::ptr::write_bytes(data.cast::<u8>(), 0, SIZE as usize);
            pc.push((b, data.cast::<u8>()));
        }
        let pc_ms = began.elapsed().as_secs_f64() * 1e3;
        let after_pc = local_used(&adapter3);
        let began = std::time::Instant::now();
        let mut card = Vec::with_capacity(n as usize);
        for _ in 0..n {
            card.push(buffer(&device, card_heap(), SIZE, D3D12_RESOURCE_STATE_COMMON)?);
        }
        let card_ms = began.elapsed().as_secs_f64() * 1e3;
        let after_card = local_used(&adapter3);
        let hashes_n = n.min(1024);
        let mut hashes = Vec::with_capacity(hashes_n as usize);
        for _ in 0..hashes_n {
            hashes.push(buffer(&device, card_heap(), 48, D3D12_RESOURCE_STATE_COMMON)?);
        }
        let after_hashes = local_used(&adapter3);
        let said = device.GetResourceAllocationInfo(
            0,
            &[D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 48,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            }],
        );
        println!("a buffer of 48 bytes, as D3D12 says: {} bytes, aligned to {}", said.SizeInBytes, said.Alignment);
        println!(
            "making: PC side {:.3} ms a buffer, card side {:.3} ms a buffer; card memory: PC sides +{} MB, card sides +{} MB \
             ({} KiB a buffer), {} hash buffers of 48 bytes +{} MB ({} KiB each)",
            pc_ms / n as f64,
            card_ms / n as f64,
            after_pc.saturating_sub(used) >> 20,
            after_card.saturating_sub(after_pc) >> 20,
            (after_card.saturating_sub(after_pc) / n) >> 10,
            hashes_n,
            after_hashes.saturating_sub(after_card) >> 20,
            (after_hashes.saturating_sub(after_card) / hashes_n) >> 10,
        );
        drop(hashes);

        let scratch = buffer(&device, card_heap(), n * SIZE, D3D12_RESOURCE_STATE_COMMON)?;
        let stamps: ID3D12QueryHeap = {
            let mut q: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut q)?;
            q.ok_or_else(windows::core::Error::empty)?
        };
        let readback = buffer(
            &device,
            D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
            16,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        let ticks = queue.GetTimestampFrequency()? as f64;
        // Records `body` between two timestamps, runs it, waits; (CPU ms recording, card ms).
        let mut timed = |body: &dyn Fn(&ID3D12GraphicsCommandList)| -> windows::core::Result<(f64, f64)> {
            allocator.Reset()?;
            list.Reset(&allocator, None)?;
            let began = std::time::Instant::now();
            list.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            body(&list);
            list.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            let recorded = began.elapsed().as_secs_f64() * 1e3;
            list.ResolveQueryData(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &readback, 0);
            list.Close()?;
            queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            wait()?;
            let mut data = std::ptr::null_mut();
            readback.Map(0, None, Some(&mut data))?;
            let t = std::slice::from_raw_parts(data.cast::<u64>(), 2);
            let gpu = t[1].saturating_sub(t[0]) as f64 / ticks * 1e3;
            readback.Unmap(0, None);
            Ok((recorded, gpu))
        };

        let mut random = Lcg(0x5eed);
        let changed = (n * percent / 100).max(1);
        let mut sum = [0f64; 6];
        for frame in 0..frames {
            // The CPU writes what changed (both ways alike).
            let began = std::time::Instant::now();
            let mut sent: Vec<(usize, u64, u64)> = Vec::new();
            for _ in 0..changed {
                let i = random.below(n) as usize;
                for _ in 0..runs {
                    let at = random.below(SIZE - run_bytes) & !3;
                    std::ptr::write_bytes(pc[i].1.add(at as usize), frame as u8, run_bytes as usize);
                    sent.push((i, at, run_bytes));
                }
            }
            let write_ms = began.elapsed().as_secs_f64() * 1e3;
            // On the card: one copy per run up to the card's side.
            let (up_cpu, up_gpu) = timed(&|l| {
                for &(i, at, len) in &sent {
                    l.CopyBufferRegion(&card[i], at, &pc[i].0, at, len);
                }
            })?;
            // The card reads every buffer once: over the bus, then from its own memory.
            let (_, read_pc) = timed(&|l| {
                for (i, (b, _)) in pc.iter().enumerate() {
                    l.CopyBufferRegion(&scratch, i as u64 * SIZE, b, 0, SIZE);
                }
            })?;
            let (_, read_card) = timed(&|l| {
                for (i, b) in card.iter().enumerate() {
                    l.CopyBufferRegion(&scratch, i as u64 * SIZE, b, 0, SIZE);
                }
            })?;
            if frame > 0 {
                // (The first frame warms up.)
                for (s, v) in sum.iter_mut().zip([write_ms, up_cpu, up_gpu, read_pc, read_card, sent.len() as f64]) {
                    *s += v;
                }
            }
        }
        let f = (frames - 1).max(1) as f64;
        let [write_ms, up_cpu, up_gpu, read_pc, read_card, sent] = sum.map(|s| s / f);
        println!(
            "a frame: CPU writing what changed {write_ms:.3} ms (both ways); card sides: recording {sent:.0} copies up {up_cpu:.3} ms, \
             the card's time for them {up_gpu:.3} ms; the card reading all {} MB: from the PC's memory {read_pc:.3} ms ({:.1} GB/s), \
             from its own {read_card:.3} ms ({:.1} GB/s)",
            (n * SIZE) >> 20,
            (n * SIZE) as f64 / read_pc.max(1e-6) / 1e6,
            (n * SIZE) as f64 / read_card.max(1e-6) / 1e6,
        );
        let _ = CloseHandle(event);
    }
    Ok(())
}
