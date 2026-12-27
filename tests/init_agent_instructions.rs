//! Black-box tests for `vat init`'s agent-instructions offer and for re-running
//! `vat init` in an initialized project. See `common` for the harness.
#![cfg(unix)]

mod common;

use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;

use common::{MARKER, World, ok, stderr, stdout};

const NOTE: &str =
    "note: agent instructions not added; run vat init --agent-instructions to add them\n";
const INITIALIZED: &str = "initialized backlog/ with prefix abc\n";
const ALREADY: &str = "backlog/ already initialized with prefix abc\n";

// ---------------------------------------------------------------------------
// Re-running init
// ---------------------------------------------------------------------------

// @spec CMD-INIT-001, CMD-INIT-010
#[test]
fn rerun_succeeds_and_leaves_backlog_untouched() {
    let w = World::initialized();
    w.write("backlog/README.md", "edited by the user\n");
    let before = w.backlog_snapshot();
    for args in [
        &["init"][..],
        &["init", "abc"],
        &["init", "ABC"],
        &["init", "--agent-instructions"],
    ] {
        let out = w.vat(args);
        ok(&out);
        assert!(stdout(&out).starts_with(ALREADY), "{}", stdout(&out));
        assert_eq!(w.backlog_snapshot(), before, "`vat {}`", args.join(" "));
    }
    assert!(w.has_section("AGENTS.md"));
}

// @spec CMD-INIT-008
#[test]
fn rerun_with_unusable_backlog_fails_without_writing() {
    for toml in [None, Some("[project]\n"), Some("not toml")] {
        let w = World::new();
        std::fs::create_dir(w.path("backlog")).expect("create backlog/");
        if let Some(text) = toml {
            w.write("backlog/vat.toml", text);
        }
        let before = w.backlog_snapshot();
        let out = w.vat(&["init", "abc", "--agent-instructions"]);
        assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
        assert!(
            stderr(&out)
                .starts_with("error: backlog/ already exists but its vat.toml is missing or invalid; fix it by hand: "),
            "stderr: {}",
            stderr(&out)
        );
        assert!(!stderr(&out).contains("run `vat init`"), "{}", stderr(&out));
        assert_eq!(stdout(&out), "");
        assert_eq!(w.backlog_snapshot(), before);
        assert!(!w.path("AGENTS.md").exists());
    }
}

// @spec CMD-INIT-009
#[test]
fn rerun_with_different_prefix_fails_without_writing() {
    let w = World::initialized();
    let before = w.backlog_snapshot();
    let out = w.vat(&["init", "xyz", "--agent-instructions"]);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    assert_eq!(
        stderr(&out),
        "error: backlog/ already exists with prefix abc\n"
    );
    assert_eq!(stdout(&out), "");
    assert_eq!(w.backlog_snapshot(), before);
    assert!(!w.path("AGENTS.md").exists());
}

// ---------------------------------------------------------------------------
// Choosing files
// ---------------------------------------------------------------------------

// @spec CMD-INIT-011
#[test]
fn marker_in_either_file_means_nothing_to_offer() {
    for marked in ["AGENTS.md", "CLAUDE.md"] {
        let w = World::initialized();
        w.write("AGENTS.md", "agents\n");
        w.write("CLAUDE.md", "claude\n");
        w.write(marked, &format!("{MARKER}\nreworded by the user\n"));
        let before = (w.read("AGENTS.md"), w.read("CLAUDE.md"));

        let plain = w.vat(&["init"]);
        ok(&plain);
        assert_eq!(stderr(&plain), "", "no note when there is nothing to add");
        let flagged = w.vat(&["init", "--agent-instructions"]);
        ok(&flagged);
        assert_eq!(stdout(&flagged), ALREADY);
        let tty = w.vat_tty(&["init"], "y\n");
        ok(&tty);
        assert!(!stdout(&tty).contains("[y/N]"), "{}", stdout(&tty));

        assert_eq!((w.read("AGENTS.md"), w.read("CLAUDE.md")), before);
    }
}

// @spec CMD-INIT-012, CMD-INIT-013, CMD-INIT-022
#[test]
fn creates_agents_md_when_neither_exists() {
    let w = World::new();
    let out = w.vat(&["init", "abc", "--agent-instructions"]);
    ok(&out);
    assert_eq!(
        stdout(&out),
        format!("{INITIALIZED}added agent instructions to AGENTS.md\n")
    );
    assert_eq!(stderr(&out), "");
    assert!(w.read("AGENTS.md").starts_with(MARKER));
    assert!(!w.path("CLAUDE.md").exists());
}

// @spec CMD-INIT-012, CMD-INIT-022
#[test]
fn uses_the_only_file_that_exists() {
    for (present, absent) in [("AGENTS.md", "CLAUDE.md"), ("CLAUDE.md", "AGENTS.md")] {
        let w = World::new();
        w.write(present, "# Mine\n");
        let out = w.vat(&["init", "abc", "--agent-instructions"]);
        ok(&out);
        assert_eq!(
            stdout(&out),
            format!("{INITIALIZED}added agent instructions to {present}\n")
        );
        assert!(w.has_section(present));
        assert!(!w.path(absent).exists());
    }
}

// @spec CMD-INIT-012, CMD-INIT-022
#[test]
fn writes_one_copy_to_each_separate_file() {
    let w = World::new();
    w.write("AGENTS.md", "agents\n");
    w.write("CLAUDE.md", "claude\n");
    let out = w.vat(&["init", "abc", "--agent-instructions"]);
    ok(&out);
    assert_eq!(
        stdout(&out),
        format!(
            "{INITIALIZED}added agent instructions to AGENTS.md\n\
             added agent instructions to CLAUDE.md\n"
        )
    );
    for file in ["AGENTS.md", "CLAUDE.md"] {
        assert_eq!(w.read(file).matches(MARKER).count(), 1, "{file}");
    }
}

// @spec CMD-INIT-012, CMD-INIT-019
#[test]
fn symlinked_files_get_one_copy_and_stay_linked() {
    for (real, link) in [("AGENTS.md", "CLAUDE.md"), ("CLAUDE.md", "AGENTS.md")] {
        let w = World::new();
        w.write(real, "# Mine\n");
        symlink(real, w.path(link)).expect("symlink");
        ok(&w.vat(&["init", "abc", "--agent-instructions"]));
        assert_eq!(w.read(real).matches(MARKER).count(), 1);
        let meta = std::fs::symlink_metadata(w.path(link)).expect("link metadata");
        assert!(meta.file_type().is_symlink(), "{link} is still a symlink");
    }
}

// ---------------------------------------------------------------------------
// Deciding whether to write
// ---------------------------------------------------------------------------

// @spec CMD-INIT-014
#[test]
fn no_flag_skips_silently() {
    let w = World::new();
    let out = w.vat(&["init", "abc", "--no-agent-instructions"]);
    ok(&out);
    assert_eq!(stdout(&out), INITIALIZED);
    assert_eq!(stderr(&out), "");
    assert!(!w.path("AGENTS.md").exists());
}

// @spec CMD-INIT-013, CMD-INIT-014
#[test]
fn flags_suppress_the_prompt_on_a_terminal() {
    for flag in ["--agent-instructions", "--no-agent-instructions"] {
        let w = World::new();
        let out = w.vat_tty(&["init", "abc", flag], "");
        ok(&out);
        assert!(!stdout(&out).contains("[y/N]"), "{}", stdout(&out));
        assert_eq!(w.has_section("AGENTS.md"), flag == "--agent-instructions");
    }
}

// @spec CMD-INIT-015
#[test]
fn both_flags_are_a_usage_error() {
    let w = World::new();
    let out = w.vat(&[
        "init",
        "abc",
        "--agent-instructions",
        "--no-agent-instructions",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("cannot be used with"),
        "stderr: {}",
        stderr(&out)
    );
    assert!(!w.path("backlog").exists());
}

// @spec CMD-INIT-016
#[test]
fn only_an_explicit_yes_at_the_prompt_writes() {
    for (answer, writes) in [
        ("y\n", true),
        ("YES\n", true),
        ("  Yes \n", true),
        ("\n", false),
        ("n\n", false),
        ("yep\n", false),
    ] {
        let w = World::new();
        let out = w.vat_tty(&["init", "abc"], answer);
        ok(&out);
        let text = stdout(&out);
        assert_eq!(
            text.matches("Add instructions for coding agents to AGENTS.md? [y/N] ")
                .count(),
            1,
            "{answer:?}: {text}"
        );
        assert_eq!(w.has_section("AGENTS.md"), writes, "answer {answer:?}");
        assert!(w.path("backlog/vat.toml").exists());
    }
}

// @spec CMD-INIT-010, CMD-INIT-016
#[test]
fn rerun_prompts_and_names_every_target() {
    let w = World::initialized();
    w.write("AGENTS.md", "agents\n");
    w.write("CLAUDE.md", "claude\n");
    let out = w.vat_tty(&["init"], "y\n");
    ok(&out);
    let text = stdout(&out);
    assert!(
        text.contains("Add instructions for coding agents to AGENTS.md and CLAUDE.md? [y/N] "),
        "{text}"
    );
    assert!(!text.contains("Project prefix"), "{text}");
    assert!(w.has_section("AGENTS.md") && w.has_section("CLAUDE.md"));
}

// @spec CMD-INIT-017
#[test]
fn non_interactive_run_skips_with_a_note() {
    let w = World::new();
    for expected in [INITIALIZED, ALREADY] {
        let out = w.vat(&["init", "abc"]);
        ok(&out);
        assert_eq!(stdout(&out), expected);
        assert_eq!(stderr(&out), NOTE);
        assert!(!w.path("AGENTS.md").exists());
    }
}

// @spec CMD-INIT-018
#[test]
fn bad_prefix_is_rejected_before_the_prompt() {
    let w = World::new();
    let out = w.vat_tty(&["init", "ab"], "y\n");
    let text = stdout(&out);
    assert!(text.contains("must be exactly 3 characters"), "{text}");
    assert!(!text.contains("[y/N]"), "{text}");
    assert!(!w.path("backlog").exists() && !w.path("AGENTS.md").exists());
}

// @spec CMD-INIT-018
#[test]
fn nothing_is_written_until_the_prompt_is_answered() {
    let w = World::new();
    // Ctrl-C at the prompt.
    let out = w.vat_tty(&["init", "abc"], "\x03");
    assert!(stdout(&out).contains("[y/N]"), "{}", stdout(&out));
    assert!(!w.path("backlog").exists() && !w.path("AGENTS.md").exists());
}

// ---------------------------------------------------------------------------
// Writing the section
// ---------------------------------------------------------------------------

// @spec CMD-INIT-019
#[test]
fn appends_after_one_blank_line_and_keeps_existing_bytes() {
    for (existing, separator) in [
        ("", ""),
        ("# Mine\n", "\n"),
        ("# Mine", "\n\n"),
        ("# Mine\n\n", ""),
        ("# Mine\r\nwindows\r\n", "\r\n"),
        ("# Mine\r\nwindows", "\r\n\r\n"),
    ] {
        let w = World::new();
        w.write("AGENTS.md", existing);
        ok(&w.vat(&["init", "abc", "--agent-instructions"]));
        let after = w.read("AGENTS.md");
        let prefix = format!("{existing}{separator}{MARKER}");
        assert!(after.starts_with(&prefix), "{existing:?} became {after:?}");
        let section = &after[existing.len()..];
        let (lf, crlf) = (
            section.matches('\n').count(),
            section.matches("\r\n").count(),
        );
        let expected = if existing.contains("\r\n") { lf } else { 0 };
        assert_eq!(crlf, expected, "line endings for {existing:?}");
        assert!(after.ends_with('\n'));
    }
}

// @spec CMD-INIT-019
#[test]
fn keeps_existing_bytes_that_are_not_utf8() {
    let w = World::new();
    let existing = b"caf\xe9\n";
    std::fs::write(w.path("AGENTS.md"), existing).expect("write fixture");
    ok(&w.vat(&["init", "abc", "--agent-instructions"]));
    let after = std::fs::read(w.path("AGENTS.md")).expect("read AGENTS.md");
    assert!(after.starts_with(existing));
    assert!(after.len() > existing.len());
}

// @spec CMD-INIT-020
#[test]
fn section_covers_the_workflow_with_project_values() {
    let w = World::new();
    ok(&w.vat(&["init", "abc", "--agent-instructions"]));
    let text = w.read("AGENTS.md");
    for needle in [
        "`backlog/backlog.md`",
        "Keep the title to 120 characters or fewer",
        "indented lines directly under the bullet",
        "`vat sync`",
        "[abc-7k2]",
        "`backlog/items/<id>.md`",
        "`vat start <id>`",
        "`vat block <id> <blocker-id>`",
        "`vat unblock <id>`",
        "`vat done <id>`",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    for placeholder in ["{prefix}", "{title_limit}", "{n}"] {
        assert!(!text.contains(placeholder), "unrendered {placeholder}");
    }
}

// @spec CMD-INIT-020
#[test]
fn section_uses_the_configured_title_limit() {
    for (limit, expected) in [
        ("80", "Keep the title to 80 characters or fewer"),
        ("0", "Keep the title short enough to scan."),
    ] {
        let w = World::initialized();
        ok(&w.vat(&["config", "set", "sync.max_title_length", limit]));
        ok(&w.vat(&["init", "--agent-instructions"]));
        let text = w.read("AGENTS.md");
        assert!(text.contains(expected), "limit {limit}:\n{text}");
        assert!(!text.contains("120"), "limit {limit}:\n{text}");
    }
}

// @spec CMD-INIT-021
#[test]
fn failed_section_write_keeps_backlog_and_exits_2() {
    let w = World::new();
    w.write("AGENTS.md", "# Mine\n");
    let agents = w.path("AGENTS.md");
    std::fs::set_permissions(&agents, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    if std::fs::OpenOptions::new()
        .append(true)
        .open(&agents)
        .is_ok()
    {
        eprintln!("skipped: permission checks are bypassed for this user");
        return;
    }
    let out = w.vat(&["init", "abc", "--agent-instructions"]);
    assert_eq!(out.status.code(), Some(2), "stderr: {}", stderr(&out));
    assert!(stderr(&out).starts_with("error: "), "{}", stderr(&out));
    assert!(stderr(&out).contains("AGENTS.md"), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(w.path("backlog/vat.toml").exists());
    assert_eq!(w.read("AGENTS.md"), "# Mine\n");
}

// ---------------------------------------------------------------------------
// The skill's copy of the template
// ---------------------------------------------------------------------------

// @spec SKILL-INIT-005
#[test]
fn skill_carries_the_templates_verbatim() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let skill = root.join(".agents/skills/vat/SKILL.md");
    if !skill.exists() {
        // The published crate excludes `.agents/`.
        eprintln!("skipped: no skill in this source tree");
        return;
    }
    let skill = std::fs::read_to_string(skill).expect("read SKILL.md");
    for name in ["agent-instructions.md.tmpl", "README.md.tmpl"] {
        let template =
            std::fs::read_to_string(root.join("src/templates").join(name)).expect("read template");
        assert!(
            skill.contains(&template),
            "SKILL.md's copy of {name} has drifted"
        );
    }
}
