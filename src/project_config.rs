// @spec FMT-CFG-001, FMT-CFG-002, FMT-CFG-003, FMT-CFG-004, FMT-CFG-005

#![allow(dead_code)]

use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use toml::Value;

use crate::prefix::{self, PrefixError};
use crate::title_length::DEFAULT_MAX_TITLE_LENGTH;

#[derive(Debug, Error)]
pub(crate) enum ConfigError {
    #[error("malformed vat.toml: {0}")]
    Parse(String),
    #[error("vat.toml is missing the [project] table; run `vat init`")]
    MissingProject,
    #[error("vat.toml [project] table has no `id` key; run `vat init`")]
    MissingProjectId,
    #[error("vat.toml [project].id must be a string; run `vat init`")]
    ProjectIdNotString,
    #[error("vat.toml [project].id is invalid: {0}; run `vat init`")]
    InvalidProjectId(#[from] PrefixError),
    // No `vat init` pointer: re-initializing would not fix a bad value.
    #[error("vat.toml [sync].max_title_length must be a non-negative integer")]
    InvalidMaxTitleLength,
    #[error("vat.toml not found at {0}; run `vat init`")]
    NotFound(PathBuf),
    #[error("vat.toml I/O error: {0}")]
    Io(io::Error),
}

// `io::Error` is not `PartialEq`, so we can't derive it. Match unit variants
// by discriminant, payload variants by value, and `Io` by `ErrorKind` — enough
// for `assert_eq!`-style assertions in tests, matching `UserConfigError`.
impl PartialEq for ConfigError {
    fn eq(&self, other: &Self) -> bool {
        use ConfigError::{
            InvalidMaxTitleLength, InvalidProjectId, Io, MissingProject, MissingProjectId,
            NotFound, Parse, ProjectIdNotString,
        };
        match (self, other) {
            (Parse(a), Parse(b)) => a == b,
            (MissingProject, MissingProject)
            | (MissingProjectId, MissingProjectId)
            | (ProjectIdNotString, ProjectIdNotString)
            | (InvalidMaxTitleLength, InvalidMaxTitleLength) => true,
            (InvalidProjectId(a), InvalidProjectId(b)) => a == b,
            (NotFound(a), NotFound(b)) => a == b,
            (Io(a), Io(b)) => a.kind() == b.kind(),
            _ => false,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ProjectConfig {
    document: Value,
    project_id: String,
    max_title_length: usize,
}

impl ProjectConfig {
    // @spec FMT-CFG-001
    pub(crate) fn new(project_id: &str) -> Result<Self, ConfigError> {
        let normalized = validate_and_normalize(project_id)?;
        let mut document = Value::Table(toml::value::Table::new());
        write_project_id(&mut document, &normalized);
        Ok(Self {
            document,
            project_id: normalized,
            max_title_length: DEFAULT_MAX_TITLE_LENGTH,
        })
    }

    pub(crate) fn project_id(&self) -> &str {
        &self.project_id
    }

    /// The effective `[sync].max_title_length` (FMT-CFG-004); `0` disables.
    pub(crate) fn max_title_length(&self) -> usize {
        self.max_title_length
    }

    /// Set `[sync].max_title_length`, creating the `[sync]` table if absent
    /// (CMD-CFG-009). Every other section and key is preserved.
    pub(crate) fn set_max_title_length(&mut self, limit: usize) -> Result<(), ConfigError> {
        let as_i64 = i64::try_from(limit).map_err(|_| ConfigError::InvalidMaxTitleLength)?;
        let Value::Table(root) = &mut self.document else {
            unreachable!("ProjectConfig.document is always a Table");
        };
        let sync_entry = root
            .entry("sync".to_string())
            .or_insert_with(|| Value::Table(toml::value::Table::new()));
        let Value::Table(sync_table) = sync_entry else {
            unreachable!("parse rejects a non-table [sync] (FMT-CFG-005)");
        };
        sync_table.insert("max_title_length".to_string(), Value::Integer(as_i64));
        self.max_title_length = limit;
        Ok(())
    }

    // @spec FMT-CFG-001
    pub(crate) fn set_project_id(&mut self, id: &str) -> Result<(), ConfigError> {
        let normalized = validate_and_normalize(id)?;
        write_project_id(&mut self.document, &normalized);
        self.project_id = normalized;
        Ok(())
    }

    // @spec FMT-CFG-003
    pub(crate) fn serialize(&self) -> String {
        toml::to_string(&self.document)
            .expect("serializing toml::Value with string keys cannot fail")
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(ConfigError::Io)?;
        }
        std::fs::write(path, self.serialize()).map_err(ConfigError::Io)
    }
}

pub(crate) fn load(path: &Path) -> Result<ProjectConfig, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(contents) => parse(&contents),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Err(ConfigError::NotFound(path.to_path_buf()))
        }
        Err(e) => Err(ConfigError::Io(e)),
    }
}

/// The config at `path` with `project.id` set to `id` and everything else kept,
/// or a fresh one if there is no file. Fails if any other fault remains. Never
/// writes.
// @spec CMD-INIT-023, CMD-INIT-032, FMT-CFG-003
pub(crate) fn load_with_project_id(path: &Path, id: &str) -> Result<ProjectConfig, ConfigError> {
    let contents = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return ProjectConfig::new(id),
        Err(e) => return Err(ConfigError::Io(e)),
    };
    let mut document: Value = contents
        .parse()
        .map_err(|e: toml::de::Error| ConfigError::Parse(e.to_string()))?;
    let project_id = validate_and_normalize(id)?;
    write_project_id(&mut document, &project_id);
    let max_title_length = read_max_title_length(&document)?;
    Ok(ProjectConfig {
        document,
        project_id,
        max_title_length,
    })
}

// @spec FMT-CFG-001, FMT-CFG-002, FMT-CFG-003, FMT-CFG-004, FMT-CFG-005
pub(crate) fn parse(input: &str) -> Result<ProjectConfig, ConfigError> {
    let document: Value = input
        .parse::<Value>()
        .map_err(|e| ConfigError::Parse(e.to_string()))?;

    let project = document
        .get("project")
        .ok_or(ConfigError::MissingProject)?
        .as_table()
        .ok_or(ConfigError::MissingProject)?;

    let id_value = project.get("id").ok_or(ConfigError::MissingProjectId)?;
    let id_str = id_value.as_str().ok_or(ConfigError::ProjectIdNotString)?;
    let normalized = validate_and_normalize(id_str)?;
    let max_title_length = read_max_title_length(&document)?;

    Ok(ProjectConfig {
        document,
        project_id: normalized,
        max_title_length,
    })
}

// Validated eagerly on every load (FMT-CFG-005): a bad value fails any
// command, not just sync, so a config typo surfaces immediately.
fn read_max_title_length(document: &Value) -> Result<usize, ConfigError> {
    let Some(sync) = document.get("sync") else {
        return Ok(DEFAULT_MAX_TITLE_LENGTH);
    };
    let sync = sync.as_table().ok_or(ConfigError::InvalidMaxTitleLength)?;
    match sync.get("max_title_length") {
        None => Ok(DEFAULT_MAX_TITLE_LENGTH),
        Some(value) => value
            .as_integer()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(ConfigError::InvalidMaxTitleLength),
    }
}

// The project-ID *prefix* uses the relaxed alphanumeric validator
// (`prefix::validate`), not the Crockford `base32::validate` used for the
// auto-generated suffix. The prefix is chosen once by a human, so the
// readability constraint that excludes i/l/o/u is the wrong rule here.
fn validate_and_normalize(id: &str) -> Result<String, ConfigError> {
    prefix::validate(id)?;
    Ok(id.to_ascii_lowercase())
}

fn write_project_id(document: &mut Value, id: &str) {
    let Value::Table(root) = document else {
        unreachable!("ProjectConfig.document is always a Table");
    };
    let project_entry = root
        .entry("project".to_string())
        .or_insert_with(|| Value::Table(toml::value::Table::new()));
    // If someone hand-edited [project] to a non-table value, replace it.
    if !project_entry.is_table() {
        *project_entry = Value::Table(toml::value::Table::new());
    }
    let Value::Table(project_table) = project_entry else {
        unreachable!("just-ensured Table");
    };
    project_table.insert("id".to_string(), Value::String(id.to_string()));
}

#[cfg(test)]
mod tests {
    use super::{ConfigError, ProjectConfig, parse};
    use crate::prefix::PrefixError;

    // @spec FMT-CFG-001
    #[test]
    fn parse_accepts_valid_project_id() {
        let input = "[project]\nid = \"bar\"\n";
        let cfg = parse(input).expect("valid config should parse");
        assert_eq!(cfg.project_id(), "bar");
    }

    // @spec FMT-CFG-001
    #[test]
    fn parse_normalizes_uppercase_project_id_to_lowercase() {
        let input = "[project]\nid = \"BaR\"\n";
        let cfg = parse(input).expect("mixed-case base32 should parse");
        assert_eq!(cfg.project_id(), "bar");
    }

    // @spec FMT-CFG-002
    #[test]
    fn parse_rejects_missing_project_table() {
        let input = "[other]\nkey = \"value\"\n";
        assert_eq!(parse(input).err(), Some(ConfigError::MissingProject));
    }

    // @spec FMT-CFG-002
    #[test]
    fn parse_rejects_empty_input() {
        assert_eq!(parse("").err(), Some(ConfigError::MissingProject));
    }

    // @spec FMT-CFG-002
    #[test]
    fn parse_rejects_missing_project_id_key() {
        let input = "[project]\n";
        assert_eq!(parse(input).err(), Some(ConfigError::MissingProjectId));
    }

    // @spec FMT-CFG-002
    #[test]
    fn parse_rejects_non_string_project_id() {
        let input = "[project]\nid = 42\n";
        assert_eq!(parse(input).err(), Some(ConfigError::ProjectIdNotString));
    }

    // @spec FMT-CFG-001, FMT-CFG-002
    #[test]
    fn parse_rejects_wrong_length_project_id() {
        let input = "[project]\nid = \"fooo\"\n";
        assert_eq!(
            parse(input).err(),
            Some(ConfigError::InvalidProjectId(PrefixError::WrongLength {
                expected: 3,
                got: 4,
            }))
        );
    }

    // @spec FMT-CFG-001
    #[test]
    fn parse_accepts_alphanumeric_prefix_rejected_by_crockford() {
        // 'l', 'i', 'o', 'u' and digits are all valid in a human-chosen prefix.
        for id in ["lib", "ui0", "iou", "123"] {
            let input = format!("[project]\nid = \"{id}\"\n");
            let cfg = parse(&input).unwrap_or_else(|e| panic!("{id:?} should parse: {e:?}"));
            assert_eq!(cfg.project_id(), id);
        }
    }

    // @spec FMT-CFG-001, FMT-CFG-002
    #[test]
    fn parse_rejects_non_alphanumeric_char_in_project_id() {
        // The '-' separator must be rejected so `[<prefix>-<suffix>]` tokens parse.
        let input = "[project]\nid = \"a-b\"\n";
        assert_eq!(
            parse(input).err(),
            Some(ConfigError::InvalidProjectId(PrefixError::InvalidChar {
                ch: '-',
                pos: 1,
            }))
        );
    }

    // @spec FMT-CFG-002
    #[test]
    fn parse_rejects_malformed_toml() {
        let input = "[project\nid = \"bar\"\n";
        match parse(input) {
            Err(ConfigError::Parse(_)) => {}
            other => panic!("expected ConfigError::Parse, got {other:?}"),
        }
    }

    // @spec FMT-CFG-002
    #[test]
    fn error_messages_point_users_at_vat_init() {
        for err in [
            ConfigError::MissingProject,
            ConfigError::MissingProjectId,
            ConfigError::ProjectIdNotString,
            ConfigError::InvalidProjectId(PrefixError::WrongLength {
                expected: 3,
                got: 4,
            }),
            ConfigError::NotFound(std::path::PathBuf::from("backlog/vat.toml")),
        ] {
            let msg = err.to_string();
            assert!(
                msg.contains("vat init"),
                "error message {msg:?} should mention `vat init`"
            );
        }
    }

    // @spec FMT-CFG-003
    #[test]
    fn round_trip_preserves_unknown_top_level_sections() {
        let input = "[project]\nid = \"bar\"\n\n[user]\nname = \"jared\"\n";
        let cfg = parse(input).unwrap();
        let out = cfg.serialize();
        let reparsed: toml::Value = out.parse().unwrap();
        assert_eq!(
            reparsed
                .get("user")
                .and_then(|v| v.get("name"))
                .and_then(|v| v.as_str()),
            Some("jared")
        );
        assert_eq!(
            reparsed
                .get("project")
                .and_then(|v| v.get("id"))
                .and_then(|v| v.as_str()),
            Some("bar")
        );
    }

    // @spec FMT-CFG-003
    #[test]
    fn round_trip_preserves_unknown_keys_in_project_table() {
        let input = "[project]\nid = \"bar\"\nextra = \"keep me\"\nnumber = 42\n";
        let cfg = parse(input).unwrap();
        let out = cfg.serialize();
        let reparsed: toml::Value = out.parse().unwrap();
        let project = reparsed.get("project").unwrap();
        assert_eq!(project.get("id").and_then(|v| v.as_str()), Some("bar"));
        assert_eq!(
            project.get("extra").and_then(|v| v.as_str()),
            Some("keep me")
        );
        assert_eq!(
            project.get("number").and_then(toml::Value::as_integer),
            Some(42)
        );
    }

    // @spec FMT-CFG-001
    #[test]
    fn new_creates_config_with_normalized_id() {
        let cfg = ProjectConfig::new("BaR").unwrap();
        assert_eq!(cfg.project_id(), "bar");
        let serialized = cfg.serialize();
        let reparsed = parse(&serialized).unwrap();
        assert_eq!(reparsed.project_id(), "bar");
    }

    // @spec FMT-CFG-001
    #[test]
    fn new_rejects_invalid_project_id() {
        assert!(matches!(
            ProjectConfig::new("ab"),
            Err(ConfigError::InvalidProjectId(PrefixError::WrongLength {
                expected: 3,
                got: 2,
            }))
        ));
    }

    // @spec FMT-CFG-001, FMT-CFG-003
    #[test]
    fn set_project_id_updates_value_and_preserves_unknown_sections() {
        let input = "[project]\nid = \"bar\"\n\n[user]\nname = \"jared\"\n";
        let mut cfg = parse(input).unwrap();
        cfg.set_project_id("BaZ").unwrap();
        assert_eq!(cfg.project_id(), "baz");
        let serialized = cfg.serialize();
        let reparsed = parse(&serialized).unwrap();
        assert_eq!(reparsed.project_id(), "baz");
        let raw: toml::Value = serialized.parse().unwrap();
        assert_eq!(
            raw.get("user")
                .and_then(|v| v.get("name"))
                .and_then(|v| v.as_str()),
            Some("jared")
        );
    }

    // @spec FMT-CFG-001
    #[test]
    fn set_project_id_rejects_invalid_id_without_mutating() {
        let input = "[project]\nid = \"bar\"\n";
        let mut cfg = parse(input).unwrap();
        assert!(cfg.set_project_id("bad-id").is_err());
        assert_eq!(cfg.project_id(), "bar");
    }

    // ── FMT-CFG-004/005: [sync].max_title_length ──────────────────────────

    // @spec FMT-CFG-004
    #[test]
    fn max_title_length_defaults_to_120_when_sync_table_absent() {
        let cfg = parse("[project]\nid = \"vat\"\n").unwrap();
        assert_eq!(cfg.max_title_length(), 120);
    }

    // @spec FMT-CFG-004
    #[test]
    fn max_title_length_defaults_to_120_when_sync_table_empty() {
        let cfg = parse("[project]\nid = \"vat\"\n\n[sync]\n").unwrap();
        assert_eq!(cfg.max_title_length(), 120);
    }

    // @spec FMT-CFG-004
    #[test]
    fn max_title_length_reads_configured_value() {
        let cfg = parse("[project]\nid = \"vat\"\n\n[sync]\nmax_title_length = 80\n").unwrap();
        assert_eq!(cfg.max_title_length(), 80);
    }

    // @spec FMT-CFG-004
    #[test]
    fn max_title_length_accepts_zero() {
        let cfg = parse("[project]\nid = \"vat\"\n\n[sync]\nmax_title_length = 0\n").unwrap();
        assert_eq!(cfg.max_title_length(), 0);
    }

    // @spec FMT-CFG-004, FMT-CFG-003
    #[test]
    fn unknown_sync_keys_are_ignored_and_preserved() {
        let cfg = parse("[project]\nid = \"vat\"\n\n[sync]\nmax_title_len = 80\n").unwrap();
        assert_eq!(
            cfg.max_title_length(),
            120,
            "misspelled key falls back to default"
        );
        assert!(cfg.serialize().contains("max_title_len = 80"));
    }

    // @spec FMT-CFG-005
    #[test]
    fn parse_rejects_invalid_max_title_length_naming_the_key() {
        for bad in [
            "[sync]\nmax_title_length = -1\n",
            "[sync]\nmax_title_length = \"120\"\n",
            "[sync]\nmax_title_length = 120.0\n",
            "[sync]\nmax_title_length = true\n",
            "sync = 5\n",
        ] {
            let input = format!("{bad}[project]\nid = \"vat\"\n");
            let err = parse(&input).expect_err(&format!("should reject {bad:?}"));
            let msg = err.to_string();
            assert!(
                msg.contains("[sync].max_title_length"),
                "{bad:?}: error names the key: {msg}"
            );
            assert!(!msg.contains("vat init"), "{bad:?}: no init pointer: {msg}");
        }
    }
}
