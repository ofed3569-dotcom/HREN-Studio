// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::Files;
use crate::{graph::Graph, network::Config};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Progress,
    Stop,
    Hardware,
    Release,
    Chat,
    Session(SessionCommand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SessionCommand {
    State,
    New,
    Demo,
    Open,
    Recent,
    Recover,
    DropCheckpoint,
    SaveVariant,
    RemoveVariant,
    TrainMixture,
    TrainGoal,
    Reply,
    Evaluate,
    Csv,
    LoadUrl,
    LoadImages,
    LoadVideo,
    ImageInput,
    InstallVision,
    ExportVisionTokens,
    Estimate,
    Save,
    Validate,
    Predict,
    Export,
    Expert(ExpertCommand),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExpertCommand {
    Add,
    Train,
    Resume,
    Import,
    Duplicate,
    Remove,
    Rename,
}

impl Command {
    pub(super) fn parse(name: &str) -> Self {
        use ExpertCommand as E;
        use SessionCommand as S;
        let session = match name {
            "progress" => return Self::Progress,
            "stop" => return Self::Stop,
            "hardware" => return Self::Hardware,
            "release" => return Self::Release,
            "chat" => return Self::Chat,
            "state" => S::State,
            "new" => S::New,
            "demo" => S::Demo,
            "open" => S::Open,
            "recent" => S::Recent,
            "recover" => S::Recover,
            "dropCheckpoint" => S::DropCheckpoint,
            "saveVariant" => S::SaveVariant,
            "removeVariant" => S::RemoveVariant,
            "trainMixture" => S::TrainMixture,
            "trainGoal" => S::TrainGoal,
            "evaluate" => S::Evaluate,
            "reply" => S::Reply,
            "csv" => S::Csv,
            "loadUrl" => S::LoadUrl,
            "loadImages" => S::LoadImages,
            "loadVideo" => S::LoadVideo,
            "imageInput" => S::ImageInput,
            "installVision" => S::InstallVision,
            "exportVisionTokens" => S::ExportVisionTokens,
            "estimate" => S::Estimate,
            "save" => S::Save,
            "validate" => S::Validate,
            "predict" => S::Predict,
            "export" => S::Export,
            "add" => S::Expert(E::Add),
            "train" => S::Expert(E::Train),
            "resume" => S::Expert(E::Resume),
            "import" => S::Expert(E::Import),
            "duplicate" => S::Expert(E::Duplicate),
            "remove" => S::Expert(E::Remove),
            "rename" => S::Expert(E::Rename),
            _ => S::Unknown,
        };
        Self::Session(session)
    }
}

pub(super) fn number(v: &Value) -> Result<u32> {
    v.as_u64().and_then(|i| i.try_into().ok()).context("number")
}

pub(super) fn string(v: &Value) -> Result<&str> {
    v.as_str().context("input")
}

pub(super) fn graph(v: &Value) -> Result<Graph> {
    serde_json::from_value(v.clone()).context("graph")
}

pub(super) fn read_config(v: &Value) -> Result<Config> {
    let c: Config = serde_json::from_value(v.clone()).context("config")?;
    c.validate().context("config")?;
    Ok(c)
}

pub(super) fn safe_pick(files: &dyn Files, extension: &str, save: bool) -> Result<Option<PathBuf>> {
    let Some(mut file) = files.choose(extension, save) else {
        return Ok(None);
    };
    if save && file.extension().is_none() {
        file.set_extension(extension);
        ensure!(!file.exists(), "exists");
    }
    ensure!(
        file.extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(extension)),
        "extension"
    );
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Selected(Option<PathBuf>);

    impl Files for Selected {
        fn choose(&self, _extension: &str, _save: bool) -> Option<PathBuf> {
            self.0.clone()
        }
    }

    #[test]
    fn wire_commands_keep_their_dispatch_categories() {
        assert_eq!(Command::parse("stop"), Command::Stop);
        assert_eq!(Command::parse("chat"), Command::Chat);
        assert_eq!(
            Command::parse("save"),
            Command::Session(SessionCommand::Save)
        );
        assert_eq!(
            Command::parse("resume"),
            Command::Session(SessionCommand::Expert(ExpertCommand::Resume))
        );
        assert_eq!(
            Command::parse("other"),
            Command::Session(SessionCommand::Unknown)
        );
    }

    #[test]
    fn malformed_fields_keep_their_error_codes() {
        for value in [json!(-1), json!(2.5), json!(4294967296u64), json!("2")] {
            assert_eq!(number(&value).unwrap_err().to_string(), "number");
        }
        assert_eq!(number(&json!(2)).unwrap(), 2);
        assert_eq!(string(&Value::Null).unwrap_err().to_string(), "input");
        assert_eq!(graph(&json!({})).unwrap_err().to_string(), "graph");
        assert_eq!(read_config(&json!({})).unwrap_err().to_string(), "config");
    }

    #[test]
    fn file_selection_preserves_cancel_and_extension_rules() {
        assert!(safe_pick(&Selected(None), "hren", false).unwrap().is_none());
        let file = PathBuf::from("example.HREN");
        assert_eq!(
            safe_pick(&Selected(Some(file.clone())), "hren", false).unwrap(),
            Some(file)
        );
        let invalid = PathBuf::from("example.csv");
        assert_eq!(
            safe_pick(&Selected(Some(invalid)), "hren", false)
                .unwrap_err()
                .to_string(),
            "extension"
        );
    }
}
