// @spec CMD-INIT-011, CMD-INIT-012, CMD-INIT-016, CMD-INIT-019, CMD-INIT-020, CMD-INIT-021

//! The agent-instructions section `vat init` offers to add to `AGENTS.md` /
//! `CLAUDE.md`: finding the target files, rendering the text, appending it.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;

use thiserror::Error;

/// First line of the section, and the only test for whether it is present.
const MARKER: &str = "<!-- vat:agent-instructions -->";
const TEMPLATE: &str = include_str!("templates/agent-instructions.md.tmpl");
const AGENTS: &str = "AGENTS.md";
const CLAUDE: &str = "CLAUDE.md";

#[derive(Debug, Error)]
pub(crate) enum AgentFileError {
    #[error("could not read {file}")]
    Read {
        file: &'static str,
        source: io::Error,
    },
    #[error("could not add agent instructions to {file}")]
    Write {
        file: &'static str,
        source: io::Error,
    },
}

/// The files the section should be added to, or none if it is already present.
// @spec CMD-INIT-011, CMD-INIT-012
pub(crate) fn targets(root: &Path) -> Result<Vec<&'static str>, AgentFileError> {
    let mut found = Vec::new();
    let mut resolved = Vec::new();
    for file in [AGENTS, CLAUDE] {
        let path = root.join(file);
        if !path.exists() {
            continue;
        }
        let read_error = |source| AgentFileError::Read { file, source };
        if contains(&fs::read(&path).map_err(read_error)?, MARKER.as_bytes()) {
            return Ok(Vec::new());
        }
        let real = path.canonicalize().map_err(read_error)?;
        if !resolved.contains(&real) {
            resolved.push(real);
            found.push(file);
        }
    }
    if found.is_empty() {
        found.push(AGENTS);
    }
    Ok(found)
}

// @spec CMD-INIT-016
pub(crate) fn prompt_text(targets: &[&str]) -> String {
    format!(
        "Add instructions for coding agents to {}? [y/N] ",
        targets.join(" and ")
    )
}

/// Whether a line typed at the prompt is an explicit yes.
// @spec CMD-INIT-016
pub(crate) fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

// @spec CMD-INIT-020
pub(crate) fn render(prefix: &str, max_title_length: usize) -> String {
    let title_limit = if max_title_length == 0 {
        "Keep the title short enough to scan.".to_string()
    } else {
        format!(
            "Keep the title to {max_title_length} characters or fewer, not counting \
             `[...]` tags; `vat sync` rejects longer ones and changes nothing."
        )
    };
    TEMPLATE
        .replace("{prefix}", prefix)
        .replace("{title_limit}", &title_limit)
}

/// Append `section` to `root/file`, creating the file if needed. Existing
/// bytes are never rewritten, and symlinks are followed rather than replaced.
// @spec CMD-INIT-019, CMD-INIT-021
pub(crate) fn append(root: &Path, file: &'static str, section: &str) -> Result<(), AgentFileError> {
    let path = root.join(file);
    let existing = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(source) => return Err(AgentFileError::Read { file, source }),
    };
    let addition = addition(&existing, section);
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .and_then(|mut f| f.write_all(addition.as_bytes()))
        .map_err(|source| AgentFileError::Write { file, source })
}

/// The section with the separator and line endings that suit `existing`.
fn addition(existing: &[u8], section: &str) -> String {
    let crlf = contains(existing, b"\r\n");
    let blank_lines =
        if existing.is_empty() || existing.ends_with(b"\n\n") || existing.ends_with(b"\n\r\n") {
            ""
        } else if existing.ends_with(b"\n") {
            "\n"
        } else {
            "\n\n"
        };
    let text = format!("{blank_lines}{section}");
    if crlf {
        text.replace('\n', "\r\n")
    } else {
        text
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::{MARKER, TEMPLATE};

    // @spec CMD-INIT-011
    #[test]
    fn template_starts_with_the_marker_line() {
        assert_eq!(TEMPLATE.lines().next(), Some(MARKER));
    }
}
