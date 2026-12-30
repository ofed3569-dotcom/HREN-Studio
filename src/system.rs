// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! The Rust process working set excludes WebView2 renderer and worker processes.
use serde_json::{Value, json};
#[cfg(windows)]
use windows::Win32::{
    Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
    System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetCurrentProcess,
    },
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
pub fn hardware() -> Value {
    let mut gpus = vec![];
    // SAFETY: DXGI returns reference-counted interfaces and a fixed-size description.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for index in 0..16 {
                let Ok(adapter) = factory.EnumAdapters1(index) else {
                    break;
                };
                if let Ok(desc) = adapter.GetDesc1()
                    && desc.Flags & 2 == 0
                {
                    let end = desc
                        .Description
                        .iter()
                        .position(|&x| x == 0)
                        .unwrap_or(desc.Description.len());
                    gpus.push(json!({"name":String::from_utf16_lossy(&desc.Description[..end]),"bytes":desc.DedicatedVideoMemory}));
                }
            }
        }
    }
    json!({"ram":memory().map(|m|m.ullTotalPhys),"threads":std::thread::available_parallelism().ok().map(|x|x.get()),"gpus":gpus})
}
#[cfg(not(windows))]
pub fn available() -> Option<u64> {
    None
}
#[cfg(not(windows))]
pub fn rss() -> Option<usize> {
    None
}
#[cfg(not(windows))]
pub fn hardware() -> Value {
    json!({})
}
