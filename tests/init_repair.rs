//! Black-box tests for `vat init --yes` and for `vat init` repairing a missing
//! or invalid `backlog/vat.toml`. See `common` for the harness.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt as _;
use std::process::Output;

use common::{World, ok, stderr, stdout};

const BY_HAND: &str =
    "error: backlog/ already exists but its vat.toml is missing or invalid; fix it by hand: ";
const REPAIRED: &str = "repaired backlog/vat.toml\nbacklog/ already initialized with prefix abc\n";
const CONFIG: &str = "[project]\nid = \"abc\"\n";

/// `project.id` faults, each repairable when the rest of the file is sound.
const BAD_IDS: [&str; 5] = [
    "",
    "project = 5\n",
    "[project]\n",
    "[project]\nid = 5\n",
    "[project]\nid = \"toolong\"\n",
];

/// An initialized project with one open task, one finished one, and no
/// `vat.toml`.
fn lost_config() -> World {
    let w = World::initialized();
    w.write(
        "backlog/backlog.md",
        "---\nversion: 1\n---\n- [abc-7k2] Task\n",
    );
    w.write("backlog/.used-ids", "abc-7k2\nabc-9zz\n");
    std::fs::remove_file(w.path("backlog/vat.toml")).expect("remove vat.toml");
    w
}

/// A project whose only fault is a lost config, and which has no IDs yet.
fn lost_config_without_ids() -> World {
    let w = World::initialized();
    std::fs::remove_file(w.path("backlog/vat.toml")).expect("remove vat.toml");
    w
}

/// Run and assert a user-facing failure that wrote nothing anywhere.
fn refused(w: &World, run: impl FnOnce(&World) -> Output) -> Output {
    let before = w.backlog_snapshot();
    let out = run(w);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}{}",
        stdout(&out),
        stderr(&out)
    );
    assert_eq!(w.backlog_snapshot(), before);
    assert!(!w.path("AGENTS.md").exists());
    out
}

// ---------------------------------------------------------------------------
// --yes
// ---------------------------------------------------------------------------

// @spec CMD-INIT-035, CMD-INIT-036
#[test]
fn yes_takes_the_defaults_on_first_run_and_rerun() {
    for flag in ["--yes", "-y"] {
        let w = World::new();
        let first = w.vat(&["init", "abc", flag]);
        ok(&first);
        assert_eq!(stdout(&first), "initialized backlog/ with prefix abc\n");
        assert_eq!(stderr(&first), "");
        let again = w.vat(&["init", flag]);
        ok(&again);
        assert_eq!(
            stdout(&again),
            "backlog/ already initialized with prefix abc\n"
        );
        assert_eq!(stderr(&again), "");
        assert!(!w.path("AGENTS.md").exists());
    }
}

// @spec CMD-INIT-035, CMD-INIT-036
#[test]
fn yes_never_prompts_on_a_terminal() {
    let w = World::new();
    let first = w.vat_tty_steps(&["init", "abc", "--yes"], &[]);
    ok(&first);
    assert!(!stdout(&first).contains('?'), "{}", stdout(&first));
    let w = lost_config();
    let repair = w.vat_tty_steps(&["init", "--yes"], &[]);
    ok(&repair);
    assert!(!stdout(&repair).contains('?'), "{}", stdout(&repair));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
}

// @spec CMD-INIT-013, CMD-INIT-036
#[test]
fn yes_with_agent_instructions_adds_the_section() {
    let w = World::new();
    ok(&w.vat(&["init", "abc", "--yes", "--agent-instructions"]));
    assert!(w.has_section("AGENTS.md"));
}

// @spec CMD-INIT-003, CMD-INIT-037
#[test]
fn yes_without_a_default_prefix_fails_without_prompting() {
    let expected = "error: no project prefix given; run `vat init <prefix> --yes`";
    let w = World::new();
    let out = w.vat(&["init", "--yes"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out).trim_end(), expected);
    assert!(!w.path("backlog").exists());

    let out = w.vat_tty_steps(&["init", "--yes"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out).trim_end(), expected);

    let out = refused(&lost_config_without_ids(), |w| w.vat(&["init", "--yes"]));
    assert_eq!(stderr(&out).trim_end(), expected);
}

// ---------------------------------------------------------------------------
// What is repairable
// ---------------------------------------------------------------------------

// @spec CMD-INIT-001, CMD-INIT-010, CMD-INIT-024, CMD-INIT-030, CMD-INIT-032, CMD-INIT-034
#[test]
fn repairs_a_missing_config_from_existing_ids() {
    let w = lost_config();
    let mut expected = w.backlog_snapshot();
    let out = w.vat(&["init", "--yes"]);
    ok(&out);
    assert_eq!(stdout(&out), REPAIRED);
    assert_eq!(stderr(&out), "");
    expected.insert(w.path("backlog/vat.toml"), CONFIG.into());
    assert_eq!(w.backlog_snapshot(), expected);
    ok(&w.vat(&["sync"]));
}

// @spec CMD-INIT-024, CMD-INIT-032
#[test]
fn repairs_a_bad_project_id_and_keeps_other_settings() {
    for bad in BAD_IDS {
        let w = lost_config();
        w.write(
            "backlog/vat.toml",
            &format!("{bad}\n[sync]\nmax_title_length = 80\nother = \"x\"\n\n[custom]\nkey = 1\n"),
        );
        let out = w.vat(&["init", "--yes"]);
        ok(&out);
        assert_eq!(stdout(&out), REPAIRED, "{bad:?}");
        let text = w.read("backlog/vat.toml");
        for kept in [
            "id = \"abc\"",
            "max_title_length = 80",
            "other = \"x\"",
            "[custom]",
            "key = 1",
        ] {
            assert!(text.contains(kept), "{bad:?}: {kept} missing from {text}");
        }
    }
}

// @spec CMD-INIT-008, CMD-INIT-023
#[test]
fn refuses_problems_it_cannot_repair() {
    for (config, problem) in [
        ("[project\nid = \"abc\"\n", "malformed vat.toml"),
        (
            "[project]\nid = \"abc\"\n[sync]\nmax_title_length = \"80\"\n",
            "max_title_length must be a non-negative integer",
        ),
        (
            "[project]\nid = 5\n[sync]\nmax_title_length = -1\n",
            "max_title_length must be a non-negative integer",
        ),
        (
            "sync = 1\n",
            "max_title_length must be a non-negative integer",
        ),
    ] {
        for args in [&["init", "--yes"][..], &["init"], &["init", "abc", "--yes"]] {
            let w = lost_config();
            w.write("backlog/vat.toml", config);
            let err = stderr(&refused(&w, |w| w.vat(args)));
            assert!(err.starts_with(BY_HAND), "{err}");
            assert!(err.contains(problem), "{err}");
            assert!(!err.contains("vat init"), "{err}");
        }
    }
}

// @spec CMD-INIT-023
#[test]
fn refuses_when_backlog_md_is_missing() {
    let w = lost_config();
    std::fs::remove_file(w.path("backlog/backlog.md")).unwrap();
    let err = stderr(&refused(&w, |w| w.vat(&["init", "abc", "--yes"])));
    assert!(err.starts_with(BY_HAND), "{err}");
}

// ---------------------------------------------------------------------------
// Which prefix
// ---------------------------------------------------------------------------

// @spec CMD-INIT-024, CMD-INIT-025
#[test]
fn supplied_prefix_must_match_the_one_in_use() {
    let w = lost_config();
    let out = refused(&w, |w| w.vat(&["init", "xyz", "--yes"]));
    assert_eq!(
        stderr(&out),
        "error: backlog/ already exists with prefix abc\n"
    );
    ok(&w.vat(&["init", "ABC", "--yes"]));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
}

// @spec CMD-INIT-024
#[test]
fn either_file_alone_is_enough_to_infer_the_prefix() {
    let w = lost_config();
    w.write("backlog/backlog.md", "---\nversion: 1\n---\n");
    ok(&w.vat(&["init", "--yes"]));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);

    let w = lost_config();
    std::fs::remove_file(w.path("backlog/.used-ids")).unwrap();
    ok(&w.vat(&["init", "--yes"]));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
    assert!(!w.path("backlog/.used-ids").exists());
}

// @spec CMD-INIT-024
#[test]
fn only_ids_on_bullets_count() {
    let w = lost_config();
    w.write(
        "backlog/backlog.md",
        "---\nversion: 1\n---\n- [ABC-7k2] Like [foo-111]\n  see [bar-222]\n---\n- [zzz-333] freeform\n",
    );
    ok(&w.vat(&["init", "--yes"]));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
}

// @spec CMD-INIT-026, CMD-INIT-027
#[test]
fn several_prefixes_need_one_of_them_as_the_argument() {
    let w = lost_config();
    w.write("backlog/.used-ids", "foo-111\nabc-7k2\n");
    for args in [&["init", "--yes"][..], &["init", "xyz", "--yes"], &["init"]] {
        let out = refused(&w, |w| w.vat(args));
        assert_eq!(
            stderr(&out),
            "error: existing IDs use more than one prefix (abc, foo); run `vat init <prefix>` with the one to use\n"
        );
    }
    ok(&w.vat(&["init", "foo", "--yes"]));
    assert_eq!(w.read("backlog/vat.toml"), "[project]\nid = \"foo\"\n");
}

// @spec CMD-INIT-004, CMD-INIT-028
#[test]
fn without_ids_the_supplied_prefix_is_used_once_valid() {
    let w = lost_config_without_ids();
    let out = refused(&w, |w| w.vat(&["init", "toolong", "--yes"]));
    assert!(stderr(&out).contains("exactly 3"), "{}", stderr(&out));
    ok(&w.vat(&["init", "ABC", "--yes"]));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
}

// @spec CMD-CC-001, CMD-INIT-024
#[test]
fn unreadable_ids_abort_with_their_usual_error() {
    let w = lost_config();
    w.write("backlog/.used-ids", "abc-7k2\nnonsense\n");
    let out = refused(&w, |w| w.vat(&["init", "--yes"]));
    assert!(
        stderr(&out).contains("malformed line 2"),
        "{}",
        stderr(&out)
    );

    let w = lost_config();
    w.write(
        "backlog/backlog.md",
        "---\nversion: 99\n---\n- [abc-7k2] Task\n",
    );
    let out = refused(&w, |w| w.vat(&["init", "--yes"]));
    assert!(
        stderr(&out).contains("please upgrade vat"),
        "{}",
        stderr(&out)
    );
}

// ---------------------------------------------------------------------------
// Consent
// ---------------------------------------------------------------------------

// @spec CMD-INIT-029
#[test]
fn prompt_repairs_on_enter_or_yes() {
    for answer in ["\n", "y\n", " YES \n"] {
        let w = lost_config();
        let out = w.vat_tty_steps(&["init", "--no-agent-instructions"], &[("[Y/n] ", answer)]);
        ok(&out);
        let text = stdout(&out);
        assert!(text.contains("backlog/vat.toml not found."), "{text}");
        assert!(
            text.contains("Recreate it with prefix abc (from existing IDs)? [Y/n] "),
            "{text}"
        );
        assert_eq!(w.read("backlog/vat.toml"), CONFIG, "{answer:?}");
    }
}

// @spec CMD-INIT-029
#[test]
fn prompt_for_an_invalid_file_names_the_problem() {
    let w = lost_config();
    w.write("backlog/vat.toml", "[project]\nid = 5\n");
    let out = w.vat_tty_steps(
        &["init", "abc", "--no-agent-instructions"],
        &[("[Y/n] ", "\n")],
    );
    ok(&out);
    let text = stdout(&out);
    assert!(
        text.contains("backlog/vat.toml [project].id must be a string."),
        "{text}"
    );
    // Supplied, not inferred.
    assert!(text.contains("Set project.id to abc? [Y/n] "), "{text}");
}

// @spec CMD-INIT-008, CMD-INIT-029, CMD-INIT-033
#[test]
fn declining_changes_nothing_and_skips_the_other_question() {
    // "\u{4}" is Ctrl-D: end of input is not an answer.
    for answer in ["n\n", "what\n", "\u{4}"] {
        let w = lost_config();
        let out = refused(&w, |w| w.vat_tty_steps(&["init"], &[("[Y/n] ", answer)]));
        let text = stdout(&out);
        assert!(text.contains(BY_HAND), "{answer:?}: {text}");
        assert!(!text.contains("[y/N]"), "{text}");
    }
}

// @spec CMD-INIT-018, CMD-INIT-033
#[test]
fn both_questions_are_settled_before_the_first_write() {
    let w = lost_config();
    let before = w.backlog_snapshot();
    // Ctrl-C at the second prompt.
    let out = w.vat_tty_steps(&["init"], &[("[Y/n] ", "\n"), ("[y/N] ", "\u{3}")]);
    assert!(stdout(&out).contains("[y/N] "), "{}", stdout(&out));
    assert_eq!(w.backlog_snapshot(), before);

    ok(&w.vat_tty_steps(&["init"], &[("[Y/n] ", "\n"), ("[y/N] ", "y\n")]));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
    assert!(w.read("AGENTS.md").contains("abc-"));
}

// @spec CMD-INIT-028
#[test]
fn without_ids_the_prefix_is_prompted_for_then_confirmed() {
    let w = lost_config_without_ids();
    let out = w.vat_tty_steps(
        &["init", "--no-agent-instructions"],
        &[("chars): ", "abc\n"), ("[Y/n] ", "\n")],
    );
    ok(&out);
    assert!(
        stdout(&out).contains("Recreate it with prefix abc? [Y/n] "),
        "{}",
        stdout(&out)
    );
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
}

// @spec CMD-INIT-031
#[test]
fn unattended_repair_needs_yes() {
    for w in [lost_config(), lost_config_without_ids()] {
        let out = refused(&w, |w| w.vat(&["init"]));
        assert_eq!(stdout(&out), "");
        let err = stderr(&out);
        assert!(
            err.starts_with("error: backlog/ already exists but its vat.toml is missing or invalid: vat.toml not found"),
            "{err}"
        );
        assert!(
            err.ends_with("; run `vat init --yes` to repair it\n"),
            "{err}"
        );
    }
}

// ---------------------------------------------------------------------------
// Partial failure
// ---------------------------------------------------------------------------

// @spec CMD-INIT-021, CMD-INIT-034
#[test]
fn repair_is_kept_when_the_section_cannot_be_written() {
    let w = lost_config();
    w.write("AGENTS.md", "mine\n");
    let read_only = std::fs::Permissions::from_mode(0o444);
    std::fs::set_permissions(w.path("AGENTS.md"), read_only).unwrap();
    let out = w.vat(&["init", "--yes", "--agent-instructions"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("AGENTS.md"), "{}", stderr(&out));
    assert_eq!(w.read("backlog/vat.toml"), CONFIG);
}
