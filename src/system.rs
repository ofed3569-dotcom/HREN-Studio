// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! The Rust process working set excludes WebView2 renderer and worker processes.
use serde_json::{Value, json};
#[cfg(windows)]
use windows::{
    Win32::{
        Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_REMOTE,
            DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory1,
        },
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetCurrentProcess,
        },
    },
    core::Interface,
};

#[cfg(windows)]
fn memory() -> Option<MEMORYSTATUSEX> {
    let mut info = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the OS writes to a sized, initialized structure for this call.
    unsafe { GlobalMemoryStatusEx(&mut info) }.ok()?;
    Some(info)
}
#[cfg(windows)]
pub fn available() -> Option<u64> {
    memory().map(|m| m.ullAvailPhys)
}
#[cfg(windows)]
pub fn rss() -> Option<usize> {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of_val(&m) as u32;
    // SAFETY: the pseudo-handle is current-process only. m lives through the call.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size) }.ok()?;
    Some(m.WorkingSetSize)
}
#[cfg(windows)]
pub(crate) fn hardware_adapter(desc: &DXGI_ADAPTER_DESC1) -> bool {
    let excluded = DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 | DXGI_ADAPTER_FLAG_REMOTE.0 as u32;
    if desc.Flags & excluded != 0 || (desc.VendorId, desc.DeviceId) == (0x1414, 0x008c) {
        return false;
    }
    // The fallback primary adapter can use WARP without reporting the
    // software flag. DXGI documents this as Microsoft Basic Render Driver.
    let end = desc
        .Description
        .iter()
        .position(|&x| x == 0)
        .unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..end]);
    ![
        "Microsoft Basic Render Driver",
        "Microsoft Basic Display Adapter",
    ]
    .iter()
    .any(|fallback| name.trim().eq_ignore_ascii_case(fallback))
}
#[cfg(windows)]
pub fn hardware() -> Value {
    let mut gpus = vec![];
    // SAFETY: DXGI returns reference-counted interfaces and a fixed-size description.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for index in 0..u32::MAX {
                let Ok(adapter) = factory.EnumAdapters1(index) else {
                    break;
                };
                if let Ok(desc) = adapter.GetDesc1()
                    && hardware_adapter(&desc)
                {
                    let end = desc
                        .Description
                        .iter()
                        .position(|&x| x == 0)
                        .unwrap_or(desc.Description.len());
                    let free = adapter.cast::<IDXGIAdapter3>().ok().and_then(|a| {
                        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                        a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                            .ok()?;
                        (info.Budget > 0).then(|| info.Budget.saturating_sub(info.CurrentUsage))
                    });
                    gpus.push(json!({"name":String::from_utf16_lossy(&desc.Description[..end]),"bytes":desc.DedicatedVideoMemory,
                        "sharedBytes":desc.SharedSystemMemory,"freeBytes":free}));
                }
            }
        }
    }
    let ram = memory();
    json!({"ram":ram.as_ref().map(|m|m.ullTotalPhys),"ramAvailable":ram.as_ref().map(|m|m.ullAvailPhys),
        "threads":std::thread::available_parallelism().ok().map(|x|x.get()),"gpus":gpus})
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn adapter(name: &str, vendor: u32, device: u32, flags: u32) -> DXGI_ADAPTER_DESC1 {
        let mut desc = DXGI_ADAPTER_DESC1 {
            VendorId: vendor,
            DeviceId: device,
            Flags: flags,
            ..Default::default()
        };
        for (target, unit) in desc.Description.iter_mut().zip(name.encode_utf16()) {
            *target = unit;
        }
        desc
    }

    #[test]
    fn software_fallbacks_are_excluded_even_without_software_flag() {
        assert!(!hardware_adapter(&adapter(
            "Microsoft Basic Render Driver",
            0,
            0,
            0
        )));
        assert!(!hardware_adapter(&adapter(
            "Microsoft Basic Display Adapter",
            0,
            0,
            0
        )));
        assert!(!hardware_adapter(&adapter(
            "Render-only adapter",
            0x1414,
            0x008c,
            0
        )));
        assert!(!hardware_adapter(&adapter(
            "Software",
            0,
            0,
            DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32
        )));
        assert!(!hardware_adapter(&adapter(
            "Remote",
            0,
            0,
            DXGI_ADAPTER_FLAG_REMOTE.0 as u32
        )));
        for (name, vendor) in [
            ("NVIDIA GPU", 0x10de),
            ("AMD GPU", 0x1002),
            ("Intel GPU", 0x8086),
        ] {
            assert!(hardware_adapter(&adapter(name, vendor, 1, 0)));
        }
    }
}
#[cfg(target_os = "linux")]
fn linux_memory(field: &str) -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    info.lines().find_map(|line| {
        let value = line.strip_prefix(field)?;
        value
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    })
}
#[cfg(target_os = "linux")]
pub fn available() -> Option<u64> {
    linux_memory("MemAvailable:")
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn available() -> Option<u64> {
    None
}
#[cfg(not(windows))]
pub fn rss() -> Option<usize> {
    None
}
#[cfg(not(windows))]
pub fn hardware() -> Value {
    #[cfg(target_os = "linux")]
    let ram = linux_memory("MemTotal:");
    #[cfg(not(target_os = "linux"))]
    let ram: Option<u64> = None;
    json!({"ram":ram,"ramAvailable":available(),"threads":std::thread::available_parallelism().ok().map(|x|x.get()),"gpus":[]})
}
