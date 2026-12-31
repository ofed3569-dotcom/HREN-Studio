// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Checkpoints are local to an editing session. A new session never overwrites
//! a previous one, even if the two projects have the same display name.
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Serialize)]
pub(super) struct Snapshot {
    pub id: String,
    name: String,
    time: u64,
    bytes: u64,
    #[serde(skip)]
    pub path: PathBuf,
}

pub(super) fn allocate(home: &Path, name: &str) -> Result<PathBuf> {
    let dir = home.join("checkpoints");
    fs::create_dir_all(&dir).context("checkpoint")?;
    ensure!(!dir.is_symlink(), "checkpoint");
    let label: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut stamp = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_nanos();
    loop {
        let path = dir.join(format!("{stamp:020}-{label}.hren"));
        if !path.try_exists()? && !path.is_symlink() {
            return Ok(path);
        }
        stamp += 1;
    }
}

fn snapshot(path: PathBuf, id: String, name: String) -> Option<Snapshot> {
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.is_symlink() {
        return None;
    }
    let time = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some(Snapshot {
        path,
        id,
        name,
        time,
        bytes: meta.len(),
    })
}

pub(super) fn list(home: &Path) -> Vec<Snapshot> {
    let mut out = vec![];
    if let Some(old) = snapshot(home.join("checkpoint.hren"), "legacy".into(), String::new()) {
        out.push(old)
    }
    let dir = home.join("checkpoints");
    if !dir.is_symlink()
        && let Ok(entries) = fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "hren") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|v| v.to_str()) else {
                continue;
            };
            let Some((id, name)) = stem.split_once('-') else {
                continue;
            };
            if id.len() != 20 || !id.bytes().all(|b| b.is_ascii_digit()) || name.is_empty() {
                continue;
            }
            if let Some(item) = snapshot(path.clone(), id.into(), name.into()) {
                out.push(item)
            }
        }
    }
    out.sort_unstable_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
    out
}

pub(super) fn selected(home: &Path, id: Option<&str>) -> Result<PathBuf> {
    list(home)
        .into_iter()
        .find(|c| id.is_none_or(|i| i == c.id))
        .map(|c| c.path)
        .context("checkpoint")
}
