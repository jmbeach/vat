// @spec CMD-INIT-001, CMD-INIT-002, CMD-INIT-004, CMD-INIT-005, CMD-INIT-006, CMD-INIT-007, CMD-INIT-008, CMD-INIT-009, FMT-FM-005
// @spec CMD-INIT-023, CMD-INIT-024, CMD-INIT-025, CMD-INIT-026, CMD-INIT-027, CMD-INIT-028, CMD-INIT-032

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::backlog_file::{BacklogFile, ParsedRegion, UnsupportedVersion, check_version};
use crate::bullet::Bullet;
use crate::file_io;
use crate::prefix;
use crate::project_config::{self, ConfigError, ProjectConfig};
use crate::readme_template;
use crate::tombstone::{self, TombstoneError};

#[derive(Debug, Error)]
pub(crate) enum InitError {
    #[error(
        "backlog/ already exists but its vat.toml is missing or invalid; fix it by hand: {problem}"
    )]
    UnusableBacklog { problem: String },
    #[error(
        "backlog/ already exists but its vat.toml is missing or invalid: {problem}; run `vat init --yes` to repair it"
    )]
    RepairNeedsConsent { problem: String },
    #[error("backlog/ already exists with prefix {0}")]
    PrefixMismatch(String),
    #[error(
        "existing IDs use more than one prefix ({0}); run `vat init <prefix>` with the one to use"
    )]
    SeveralPrefixes(String),
    #[error("no project prefix given; run `vat init <prefix> --yes`")]
    NoPrefix,
    #[error("{0}")]
    InvalidPrefix(#[from] ConfigError),
    #[error("{0}")]
    Version(#[from] UnsupportedVersion),
    #[error("{0}")]
    UsedIds(#[from] TombstoneError),
    #[error("IO error initializing backlog/: {0}")]
    Io(#[from] io::Error),
}

/// What `vat init` found in the project.
#[derive(Debug)]
pub(crate) enum Existing {
    /// No `backlog/` yet.
    Absent,
    Ready(ProjectConfig),
    Repairable(Repair),
}

/// A `vat.toml` whose only fault is a missing or invalid `project.id`.
#[derive(Debug)]
pub(crate) struct Repair {
    path: PathBuf,
    problem: String,
    file_missing: bool,
    /// The prefix to repair with; `None` if there is nothing to go on.
    pub(crate) prefix: Option<String>,
    /// Whether `prefix` came from existing IDs rather than the user.
    inferred: bool,
}

impl Repair {
    /// The repaired config, not yet written.
    pub(crate) fn config(&self, prefix: &str) -> Result<ProjectConfig, InitError> {
        Ok(project_config::load_with_project_id(&self.path, prefix)?)
    }

    // @spec CMD-INIT-032
    pub(crate) fn write(&self, config: &ProjectConfig) -> Result<(), InitError> {
        Ok(config.save(&self.path)?)
    }

    // @spec CMD-INIT-029
    pub(crate) fn problem_text(&self) -> String {
        if self.file_missing {
            "backlog/vat.toml not found.".to_string()
        } else {
            format!("backlog/{}.", self.problem)
        }
    }

    // @spec CMD-INIT-029
    pub(crate) fn prompt_text(&self, prefix: &str) -> String {
        let action = if self.file_missing {
            "Recreate it with prefix"
        } else {
            "Set project.id to"
        };
        let origin = if self.inferred {
            " (from existing IDs)"
        } else {
            ""
        };
        format!("{action} {prefix}{origin}? [Y/n] ")
    }

    // @spec CMD-INIT-008
    pub(crate) fn declined(self) -> InitError {
        InitError::UnusableBacklog {
            problem: self.problem,
        }
    }

    // @spec CMD-INIT-031
    pub(crate) fn needs_consent(self) -> InitError {
        InitError::RepairNeedsConsent {
            problem: self.problem,
        }
    }
}

/// Look for an already-initialized project under `project_root`, checking the
/// supplied `prefix` against it. Never writes.
// @spec CMD-INIT-001, CMD-INIT-008, CMD-INIT-009
pub(crate) fn find_existing(
    project_root: &Path,
    prefix: Option<&str>,
) -> Result<Existing, InitError> {
    let backlog_dir = project_root.join("backlog");
    if !backlog_dir.exists() {
        return Ok(Existing::Absent);
    }
    let config = match project_config::load(&backlog_dir.join("vat.toml")) {
        Ok(config) => config,
        Err(ConfigError::Io(e)) => return Err(InitError::Io(e)),
        Err(e) => return plan_repair(&backlog_dir, &e, prefix).map(Existing::Repairable),
    };
    match prefix {
        Some(p) if !p.eq_ignore_ascii_case(config.project_id()) => {
            Err(InitError::PrefixMismatch(config.project_id().to_string()))
        }
        _ => Ok(Existing::Ready(config)),
    }
}

// @spec CMD-INIT-023, CMD-INIT-024, CMD-INIT-025, CMD-INIT-026, CMD-INIT-027, CMD-INIT-028
fn plan_repair(
    backlog_dir: &Path,
    fault: &ConfigError,
    supplied: Option<&str>,
) -> Result<Repair, InitError> {
    let path = backlog_dir.join("vat.toml");
    let backlog_md = match file_io::read_to_string(backlog_dir.join("backlog.md")) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(unusable(fault)),
        Err(e) => return Err(InitError::Io(e)),
    };
    // Any valid prefix shows whether a fault other than `project.id` remains.
    project_config::load_with_project_id(&path, "aaa").map_err(|e| unusable(&e))?;

    let supplied = supplied
        .map(|p| new_config(p).map(|c| c.project_id().to_string()))
        .transpose()?;
    let in_use = prefixes_in_use(&backlog_md, &backlog_dir.join(".used-ids"))?;
    let mut candidates = in_use.iter();
    let (prefix, inferred) = match (candidates.next(), candidates.next(), supplied) {
        (None, _, supplied) => (supplied, false),
        (Some(_), _, Some(p)) if in_use.contains(&p) => (Some(p), false),
        (Some(only), None, None) => (Some(only.clone()), true),
        (Some(only), None, Some(_)) => return Err(InitError::PrefixMismatch(only.clone())),
        (Some(_), Some(_), _) => {
            let all: Vec<&str> = in_use.iter().map(String::as_str).collect();
            return Err(InitError::SeveralPrefixes(all.join(", ")));
        }
    };
    Ok(Repair {
        path,
        problem: problem_text(fault),
        file_missing: matches!(fault, ConfigError::NotFound(_)),
        prefix,
        inferred,
    })
}

/// The distinct prefixes of the IDs on bullets and in `.used-ids`.
fn prefixes_in_use(backlog_md: &str, used_ids: &Path) -> Result<BTreeSet<String>, InitError> {
    let file = BacklogFile::parse(backlog_md);
    check_version(file.frontmatter())?;
    let on_bullets = ParsedRegion::parse(file.parsed())
        .entries
        .iter()
        .filter_map(|entry| Bullet::parse(entry.bullet_line).ok()?.id)
        .collect::<Vec<_>>();
    Ok(tombstone::read(used_ids)?
        .iter()
        .chain(&on_bullets)
        .filter_map(|id| id.split_once('-'))
        .filter(|(p, _)| prefix::validate(p).is_ok())
        .map(|(p, _)| p.to_ascii_lowercase())
        .collect())
}

fn unusable(fault: &ConfigError) -> InitError {
    InitError::UnusableBacklog {
        problem: problem_text(fault),
    }
}

/// The user just ran `vat init`; don't tell them to run it again.
fn problem_text(fault: &ConfigError) -> String {
    let text = fault.to_string();
    text.strip_suffix("; run `vat init`")
        .unwrap_or(&text)
        .to_string()
}

/// Validate `prefix` and build the config for a new backlog.
///
/// Validation is delegated to `ProjectConfig::new`, which accepts any 3 ASCII
/// alphanumeric characters (letters a-z case-insensitive, digits 0-9) — unlike
/// the Crockford suffix, the prefix is chosen once by a human so i/l/o/u are
/// allowed.
// @spec CMD-INIT-002, CMD-INIT-004
pub(crate) fn new_config(prefix: &str) -> Result<ProjectConfig, InitError> {
    Ok(ProjectConfig::new(prefix)?)
}

/// Create `project_root/backlog/`, which must not exist yet.
// @spec CMD-INIT-005, CMD-INIT-006, FMT-FM-005
pub(crate) fn create(project_root: &Path, config: &ProjectConfig) -> Result<(), InitError> {
    let backlog_dir = project_root.join("backlog");
    // If any write fails after the directory is created, remove the
    // partially-populated backlog/ so it doesn't block a retry.
    fs::create_dir_all(&backlog_dir)?;
    if let Err(e) = write_backlog_files(&backlog_dir, config, config.project_id()) {
        // Best-effort cleanup; ignore any secondary error so the original
        // write failure is what surfaces to the user.
        let _ = fs::remove_dir_all(&backlog_dir);
        return Err(e);
    }
    Ok(())
}

/// Write the four backlog files into an already-created `backlog_dir`.
///
/// Split out from `create` so that a write failure partway through can be
/// cleaned up by the caller (removing the half-populated directory) rather
/// than leaving the user with an unusable `backlog/`.
// @spec CMD-INIT-005, CMD-INIT-006, FMT-FM-005
fn write_backlog_files(
    backlog_dir: &Path,
    config: &ProjectConfig,
    normalized: &str,
) -> Result<(), InitError> {
    file_io::write(backlog_dir.join("vat.toml"), &config.serialize())?;
    file_io::write(backlog_dir.join("backlog.md"), "---\nversion: 1\n---\n")?;
    file_io::write(backlog_dir.join(".used-ids"), "")?;

    // CMD-INIT-006: render template and write README (written once; never read by any other command).
    file_io::write(
        backlog_dir.join("README.md"),
        &readme_template::render(normalized),
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// The new-project path of `vat init <prefix>`, as the dispatcher runs it.
    fn init(root: &Path, prefix: &str) -> Result<String, InitError> {
        find_existing(root, Some(prefix))?;
        let config = new_config(prefix)?;
        create(root, &config)?;
        Ok(format!(
            "initialized backlog/ with prefix {}",
            config.project_id()
        ))
    }

    // @spec CMD-INIT-008
    #[test]
    fn init_fails_when_existing_backlog_has_no_config() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("backlog")).unwrap();
        let err = init(dir.path(), "vat").unwrap_err();
        assert!(
            matches!(err, InitError::UnusableBacklog { .. }),
            "expected UnusableBacklog, got {err:?}"
        );
    }

    // @spec CMD-INIT-001
    #[test]
    fn init_does_not_create_files_when_backlog_dir_already_exists() {
        let dir = tempfile::tempdir().unwrap();
        let backlog_dir = dir.path().join("backlog");
        fs::create_dir(&backlog_dir).unwrap();
        let _ = init(dir.path(), "vat");
        // Only the pre-existing dir should be present; no files created.
        assert!(
            fs::read_dir(&backlog_dir).unwrap().next().is_none(),
            "no files should be written when already initialized"
        );
    }

    // @spec CMD-INIT-002
    #[test]
    fn init_uses_supplied_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let msg = init(dir.path(), "vat").unwrap();
        assert_eq!(msg, "initialized backlog/ with prefix vat");
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_rejects_prefix_that_is_too_short() {
        let dir = tempfile::tempdir().unwrap();
        let err = init(dir.path(), "fo").unwrap_err();
        assert!(
            matches!(err, InitError::InvalidPrefix(_)),
            "two-char prefix should be invalid"
        );
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_rejects_prefix_that_is_too_long() {
        let dir = tempfile::tempdir().unwrap();
        let err = init(dir.path(), "fooo").unwrap_err();
        assert!(
            matches!(err, InitError::InvalidPrefix(_)),
            "four-char prefix should be invalid"
        );
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_accepts_alphanumeric_prefix_rejected_by_crockford() {
        // 'l', 'i', 'o', 'u' are excluded from Crockford base32 but are valid
        // in a human-chosen prefix — `lib`, `ui0`, etc. must be accepted now.
        let dir = tempfile::tempdir().unwrap();
        let msg = init(dir.path(), "lib").unwrap();
        assert_eq!(msg, "initialized backlog/ with prefix lib");

        let dir = tempfile::tempdir().unwrap();
        let msg = init(dir.path(), "ui0").unwrap();
        assert_eq!(msg, "initialized backlog/ with prefix ui0");
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_rejects_prefix_with_non_alphanumeric_chars() {
        // The separator, whitespace, and brackets must still be rejected so
        // `[<prefix>-<suffix>]` ID tokens keep parsing.
        let dir = tempfile::tempdir().unwrap();
        for bad in ["a-b", "a b", "[ab", "ab]", "a.b"] {
            let err = init(dir.path(), bad).unwrap_err();
            assert!(
                matches!(err, InitError::InvalidPrefix(_)),
                "prefix {bad:?} should be invalid"
            );
        }
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_rejects_empty_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let err = init(dir.path(), "").unwrap_err();
        assert!(matches!(err, InitError::InvalidPrefix(_)));
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_normalizes_uppercase_prefix_to_lowercase() {
        let dir = tempfile::tempdir().unwrap();
        // "BAR" is a valid uppercase alphanumeric prefix; normalized to lowercase.
        let msg = init(dir.path(), "BAR").unwrap();
        assert!(
            msg.contains("bar"),
            "prefix should be lowercased in success message"
        );
        let toml_raw = fs::read_to_string(dir.path().join("backlog/vat.toml")).unwrap();
        assert!(
            toml_raw.contains("bar"),
            "normalized prefix should appear in vat.toml"
        );
        assert!(
            !toml_raw.contains("BAR"),
            "uppercase prefix must not appear in vat.toml"
        );
    }

    // @spec CMD-INIT-005
    #[test]
    fn init_creates_backlog_directory() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "vat").unwrap();
        assert!(dir.path().join("backlog").is_dir());
    }

    // @spec CMD-INIT-005
    #[test]
    fn init_creates_vat_toml_with_correct_project_id() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "bar").unwrap();
        let toml_raw = fs::read_to_string(dir.path().join("backlog/vat.toml")).unwrap();
        let parsed: toml::Value = toml_raw.parse().unwrap();
        let id = parsed
            .get("project")
            .and_then(|p| p.get("id"))
            .and_then(|v| v.as_str())
            .unwrap();
        assert_eq!(id, "bar");
    }

    // @spec CMD-INIT-005
    #[test]
    fn init_creates_backlog_md_with_version_1_frontmatter() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "vat").unwrap();
        let content = fs::read_to_string(dir.path().join("backlog/backlog.md")).unwrap();
        assert_eq!(content, "---\nversion: 1\n---\n");
    }

    // @spec CMD-INIT-005
    #[test]
    fn init_creates_empty_used_ids_file() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "vat").unwrap();
        let content = fs::read_to_string(dir.path().join("backlog/.used-ids")).unwrap();
        assert_eq!(content, "");
    }

    // @spec CMD-INIT-005, CMD-INIT-006
    #[test]
    fn init_creates_readme_md() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "vat").unwrap();
        let path = dir.path().join("backlog/README.md");
        assert!(path.exists(), "backlog/README.md should be created");
        let content = fs::read_to_string(&path).unwrap();
        assert_ne!(content, "");
    }

    // @spec CMD-INIT-006
    #[test]
    fn init_readme_substitutes_prefix_in_template() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path(), "baz").unwrap();
        let content = fs::read_to_string(dir.path().join("backlog/README.md")).unwrap();
        assert!(
            content.contains("baz"),
            "README should contain the project prefix"
        );
        assert!(
            !content.contains("{prefix}"),
            "README should not contain the unsubstituted placeholder"
        );
    }

    // @spec CMD-INIT-004
    #[test]
    fn init_with_invalid_prefix_does_not_create_any_files() {
        let dir = tempfile::tempdir().unwrap();
        let _ = init(dir.path(), "bad!");
        assert!(
            !dir.path().join("backlog").exists(),
            "backlog/ must not be created when prefix is invalid"
        );
    }
}
