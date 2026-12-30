// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use std::{env, fs, path::PathBuf};

const ICON: &[u8] = include_bytes!("assets/mark.ico");

fn resource(output: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_le_bytes());
    output.extend_from_slice(&32u32.to_le_bytes());
    for ordinal in [u16::MAX, kind, u16::MAX, id] {
        output.extend_from_slice(&ordinal.to_le_bytes());
    }
    // Data version, flags, neutral language, version, characteristics.
    output.extend_from_slice(&[0; 16]);
    output.extend_from_slice(data);
    output.resize(output.len().next_multiple_of(4), 0);
}

// Version resources are emitted in the same .res file as the icon. This works
// with GNU and MSVC linkers without requiring a resource compiler on PATH.
fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn block(key: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let count = if text { value.len() / 2 } else { value.len() };
    let mut bytes = vec![0, 0];
    bytes.extend_from_slice(&u16::try_from(count).unwrap().to_le_bytes());
    bytes.extend_from_slice(&u16::from(text).to_le_bytes());
    bytes.extend(wide(key));
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.extend(value);
    for child in children {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(child);
    }
    let size = u16::try_from(bytes.len()).unwrap();
    bytes[..2].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn version_info() -> Vec<u8> {
    let hi = (env!("CARGO_PKG_VERSION_MAJOR").parse::<u32>().unwrap() << 16)
        | env!("CARGO_PKG_VERSION_MINOR").parse::<u32>().unwrap();
    let lo = env!("CARGO_PKG_VERSION_PATCH").parse::<u32>().unwrap() << 16;
    let version = env!("CARGO_PKG_VERSION");
    let copyright = include_str!("COPYRIGHT").lines().next().unwrap();
    let fixed: Vec<u8> = [
        0xFEEF04BDu32,
        0x00010000,
        hi,
        lo,
        hi,
        lo,
        0x3f,
        0x2,
        0x40004,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let values: Vec<_> = [
        ("FileDescription", "HREN Studio"),
        ("InternalName", "hren-studio"),
        ("ProductName", "HREN Studio"),
        ("OriginalFilename", "HREN-Studio.exe"),
        ("FileVersion", version),
        ("ProductVersion", version),
        ("LegalCopyright", copyright),
        (
            "Comments",
            "Public Alpha | GPLv3 + Commercial License | me@olegfed.ru",
        ),
    ]
    .into_iter()
    .map(|(key, value)| block(key, &wide(value), true, &[]))
    .collect();
    let strings = block("040904B0", &[], true, &values);
    let translation = block("Translation", &[9, 4, 176, 4], false, &[]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        false,
        &[
            block("StringFileInfo", &[], true, &[strings]),
            block("VarFileInfo", &[], true, &[translation]),
        ],
    )
}

fn main() {
    println!("cargo::rerun-if-changed=COPYRIGHT");
    println!("cargo::rerun-if-changed=assets/mark.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]);
    let count = u16::from_le_bytes([ICON[4], ICON[5]]);
    let mut group = ICON[..6].to_vec();
    for id in 1..=count {
        let start = 6 + (usize::from(id) - 1) * 16;
        let entry = &ICON[start..start + 16];
        let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        resource(&mut res, 3, id, &ICON[offset..offset + length]);
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    resource(&mut res, 14, 1, &group);
    resource(&mut res, 16, 1, &version_info());
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("mark.res");
    fs::write(&path, res).expect("unable to write Windows icon resource");
    println!("cargo::rustc-link-arg-bin=hren-studio={}", path.display());
}
