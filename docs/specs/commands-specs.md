# EARS Specs: Commands other than sync

Requirements for `vat init`, `vat start`, `vat block`, `vat unblock`, `vat done`, and `vat config`. See [commands LLD](../llds/commands.md).

Status: `[x]` implemented, `[ ]` active gap, `[D]` deferred.

## Cross-cutting

- [x] **CMD-CC-001** — Every command that reads `backlog.md` shall first verify that the file's frontmatter `version` does not exceed the CLI's supported major version, and shall abort with an error before any other processing if it does.
- [x] **CMD-CC-002** — When a bullet-mutating command cannot find a bullet matching the supplied `<id>`, the system shall abort with an error and shall not write to any file.
- [x] **CMD-CC-003** — When a bullet-mutating command writes a bullet, the system shall emit markers in the canonical order defined by FMT-MARK-004.
- [x] **CMD-CC-004** — When a bullet-mutating command finds a bullet line whose leading `[id]` marker matches the supplied `<id>` but which fails to parse, the system shall abort with an error describing the parse failure (not a generic "unknown id") and shall not write to any file.

## `vat init`

- [x] **CMD-INIT-001** — When `backlog/` already exists, `vat init` shall not create, modify, or delete anything inside it except `vat.toml` as part of a repair (CMD-INIT-023 to CMD-INIT-034), and shall not prompt for a prefix unless that repair needs one (CMD-INIT-028).
- [x] **CMD-INIT-002** — When invoked with `vat init <prefix>`, the system shall use `<prefix>` as the project ID prefix.
- [x] **CMD-INIT-003** — When invoked with neither a prefix argument nor `--yes` and `backlog/` does not exist, `vat init` shall prompt the user interactively for the project ID prefix.
- [x] **CMD-INIT-004** — `vat init` shall reject any prefix that is not exactly 3 ASCII alphanumeric characters (FMT-PFX-001).
- [x] **CMD-INIT-005** — On success, `vat init` shall create `backlog/`, `backlog/vat.toml` containing `[project] id = "<prefix>"`, `backlog/backlog.md` containing only a `version: 1` frontmatter block, an empty `backlog/.used-ids`, and `backlog/README.md`.
- [x] **CMD-INIT-006** — `backlog/README.md` shall describe what VAT is, how to obtain it, the purpose of each file in `backlog/`, and the basic workflow. (Template baked into the binary as `readme_template::BACKLOG_README_TEMPLATE`; `vat init` renders and writes it via `readme_template::render`.)
- [x] **CMD-INIT-007** — After init, no VAT command shall read, validate, or rewrite `backlog/README.md`.

### Re-running init

- [x] **CMD-INIT-008** — If `backlog/` already exists, `backlog/vat.toml` is missing or invalid, and the problem is not repairable or the user declines the repair, then `vat init` shall abort with the error `backlog/ already exists but its vat.toml is missing or invalid; fix it by hand`, followed by the specific problem without a pointer to `vat init`, as a user-facing error (CMD-EXIT-002), and shall not write to any file.
- [x] **CMD-INIT-009** — If `backlog/` already exists with a valid `vat.toml` and the supplied `<prefix>` differs from `project.id` (compared case-insensitively), then `vat init` shall abort with the error `backlog/ already exists with prefix <id>` and shall not write to any file.
- [x] **CMD-INIT-010** — When `backlog/` already exists with a valid or just-repaired `vat.toml`, and `<prefix>` is omitted or matches `project.id`, `vat init` shall apply the agent-instructions behavior (CMD-INIT-011 to CMD-INIT-021), print `backlog/ already initialized with prefix <id>`, and exit 0.

### Accepting defaults

- [x] **CMD-INIT-035** — When invoked with `--yes` or `-y`, `vat init` shall not prompt or read stdin, whether or not `backlog/` exists.
- [x] **CMD-INIT-036** — When invoked with `--yes` and without `--agent-instructions`, `vat init` shall not write the section and shall not print the CMD-INIT-017 note.
- [x] **CMD-INIT-037** — If invoked with `--yes` and without `<prefix>`, and a prefix is needed because `backlog/` does not exist or a repair finds no existing IDs, then `vat init` shall abort with the error ``no project prefix given; run `vat init <prefix> --yes` `` as a user-facing error (CMD-EXIT-002) and shall not write to any file.

### Repairing vat.toml

A problem with `vat.toml` is **repairable** when `backlog/backlog.md` exists and either `vat.toml` is missing, or it is valid TOML whose only fault is `project.id`: `[project]` missing or not a table, or `id` missing, not a string, or not a valid prefix. The **prefixes in use** are the distinct prefixes of the IDs on bullets in `backlog.md`'s parsed region and of the IDs in `.used-ids` (a missing `.used-ids` counts as empty).

- [x] **CMD-INIT-023** — When `vat.toml` is not valid TOML, or `[sync]` violates FMT-CFG-005 (even if `project.id` is also invalid), or `backlog/backlog.md` is missing, `vat init` shall treat the problem as not repairable (CMD-INIT-008), with or without `--yes`.
- [x] **CMD-INIT-024** — When the problem is repairable and exactly one prefix is in use, `vat init` shall repair with that prefix.
- [x] **CMD-INIT-025** — If the problem is repairable, exactly one prefix is in use, and the supplied `<prefix>` differs from it (compared case-insensitively), then `vat init` shall abort with the CMD-INIT-009 error naming the prefix in use and shall not write to any file.
- [x] **CMD-INIT-026** — If the problem is repairable, more than one prefix is in use, and `<prefix>` is omitted or is not one of them, then `vat init` shall abort with an error listing them in alphabetical order and naming `vat init <prefix>`, as a user-facing error (CMD-EXIT-002), and shall not write to any file.
- [x] **CMD-INIT-027** — When the problem is repairable, more than one prefix is in use, and `<prefix>` is one of them, `vat init` shall repair with `<prefix>`.
- [x] **CMD-INIT-028** — When the problem is repairable and no prefix is in use, `vat init` shall repair with `<prefix>` if supplied, and otherwise with a prefix it prompts for, subject to CMD-INIT-004, CMD-INIT-031, and CMD-INIT-037.
- [x] **CMD-INIT-029** — When the problem is repairable, `--yes` is not given, and stdin and stdout are both terminals, `vat init` shall print the problem and ask once whether to repair, naming the prefix and, if it was inferred, that it came from existing IDs; it shall repair if the answer is empty, `y`, or `yes` (ignoring case and surrounding whitespace), and shall treat end of input or any other answer as declining.
- [x] **CMD-INIT-030** — When the problem is repairable and `--yes` is given, `vat init` shall repair without asking.
- [x] **CMD-INIT-031** — If the problem is repairable, `--yes` is not given, and stdin or stdout is not a terminal, then `vat init` shall abort, without prompting, with an error giving the specific problem and naming `vat init --yes`, as a user-facing error (CMD-EXIT-002), and shall not write to any file. The prefix errors (CMD-INIT-004, CMD-INIT-025, CMD-INIT-026) take precedence.
- [x] **CMD-INIT-032** — When repairing, `vat init` shall write only `project.id` to `vat.toml`, creating the file if missing and preserving every other section and key (FMT-CFG-003), and shall not write to any other file in `backlog/`.
- [x] **CMD-INIT-033** — When repairing, `vat init` shall settle every prompt, including the agent-instructions prompt, before the first write; if the user declines the repair, it shall not show the agent-instructions prompt.
- [x] **CMD-INIT-034** — When a repair succeeds, `vat init` shall print `repaired backlog/vat.toml` before the line reporting the state of `backlog/`, and shall keep the repaired file if writing the section then fails (CMD-INIT-021).

### Agent instructions

An **agent file** is `AGENTS.md` or `CLAUDE.md` in the current directory. The **marker** is `<!-- vat:agent-instructions -->`. The **section** is the rendered text of `src/templates/agent-instructions.md.tmpl`, whose first line is the marker. The **targets** are the files CMD-INIT-012 selects. CMD-INIT-011 to CMD-INIT-021 apply both to a first init and to a re-run (CMD-INIT-010).

- [x] **CMD-INIT-011** — When any agent file contains the marker, `vat init` shall neither prompt about nor write to any agent file, regardless of flags.
- [x] **CMD-INIT-012** — The targets shall be every existing agent file, counting two that resolve to the same file as one; when neither exists, the target shall be a new `AGENTS.md`.
- [x] **CMD-INIT-013** — When invoked with `--agent-instructions`, `vat init` shall write the section to the targets without prompting about it.
- [x] **CMD-INIT-014** — When invoked with `--no-agent-instructions`, `vat init` shall not write the section and shall not prompt about it.
- [x] **CMD-INIT-015** — If invoked with both `--agent-instructions` and `--no-agent-instructions`, then `vat init` shall reject the command line as a usage error (CLI-ARG-002).
- [x] **CMD-INIT-016** — When none of `--agent-instructions`, `--no-agent-instructions`, and `--yes` is given and stdin and stdout are both terminals, `vat init` shall ask once whether to add the section, naming every target, and shall write it only if the answer is `y` or `yes` (ignoring case and surrounding whitespace).
- [x] **CMD-INIT-017** — When none of `--agent-instructions`, `--no-agent-instructions`, and `--yes` is given and stdin or stdout is not a terminal, `vat init` shall not prompt about or write the section, and shall print a note to stderr naming `vat init --agent-instructions`.
- [x] **CMD-INIT-018** — When `backlog/` does not exist, `vat init` shall validate the prefix before prompting about the section, and shall write no file until that prompt is answered.
- [x] **CMD-INIT-019** — When writing the section to an existing file, `vat init` shall append it after one blank line (none if the file is empty), preserve every existing byte, use CRLF line endings if the file already contains them, and leave a symlink in place.
- [x] **CMD-INIT-020** — The section shall describe how to add a task as a single bullet, the effective `sync.max_title_length` at the time of writing (omitting the number when it is `0`), how to add detail as indented lines, what `vat sync` does with those lines, and the `start`, `block`, `unblock`, and `done` commands; it shall use the project's prefix in its example ID.
- [x] **CMD-INIT-021** — If writing the section fails, then `vat init` shall keep any `backlog/` it created and shall abort with an error naming the file, classified as an internal error (CMD-EXIT-003).
- [x] **CMD-INIT-022** — On success, `vat init` shall print `added agent instructions to <file>` for each agent file it wrote, after the line reporting the state of `backlog/`.

## `vat start <id>`

- [x] **CMD-START-001** — When `user.name` is unset in the user config, `vat start` shall abort with an error pointing the user at `vat config set user.name <name>`.
- [x] **CMD-START-002** — When the target bullet has either an `[in-progress]` marker or a `[by:...]` marker, `vat start` shall abort with an error indicating the existing claim.
- [x] **CMD-START-003** — On success, `vat start` shall add both `[in-progress]` and `[by:<user.name>]` markers to the target bullet.
- [x] **CMD-START-004** — On success, `vat start` shall print a confirmation message naming the claimed `<id>`, consistent with `vat init`'s success output.

## `vat block <id> <blocker-id>`

- [x] **CMD-BLOCK-001** — When `<id>` equals `<blocker-id>`, `vat block` shall abort with an error.
- [x] **CMD-BLOCK-002** — When no well-formed bullet matches `<blocker-id>`, `vat block` shall abort with an error (`unknown blocker: <blocker-id>`).
- [x] **CMD-BLOCK-002a** — When a bullet's leading `[id]` marker matches `<blocker-id>` but the bullet fails to parse, `vat block` shall abort with an error describing the parse failure (not a generic `unknown blocker`) and shall not write to any file.
- [x] **CMD-BLOCK-003** — When the target bullet already has `[blocked-by:<blocker-id>]` matching the supplied blocker, `vat block` shall succeed without modifying any file.
- [x] **CMD-BLOCK-004** — When the target bullet has `[blocked-by:<other>]` for a different blocker, `vat block` shall replace it with `[blocked-by:<blocker-id>]`.
- [x] **CMD-BLOCK-005** — When the target bullet has no `[blocked-by:...]` marker, `vat block` shall add `[blocked-by:<blocker-id>]` in canonical position.
- [x] **CMD-BLOCK-006** — `vat block` in v1 shall not detect blocker cycles.

## `vat unblock <id>`

- [x] **CMD-UNBLOCK-001** — When the target bullet has no `[blocked-by:...]` marker, `vat unblock` shall succeed without modifying any file.
- [x] **CMD-UNBLOCK-002** — When the target bullet has a `[blocked-by:...]` marker, `vat unblock` shall remove that marker.

## `vat done <id>`

- [x] **CMD-DONE-001** — `vat done` shall remove the entire bullet line for `<id>` from `backlog.md`.
- [x] **CMD-DONE-002** — When `backlog/items/<id>.md` exists, `vat done` shall delete it.
- [x] **CMD-DONE-003** — `vat done` shall append `<id>` to `backlog/.used-ids` if it is not already present.
- [x] **CMD-DONE-004** — `vat done` shall remove every `[blocked-by:<id>]` marker from any other bullet in the parsed region.
- [x] **CMD-DONE-005** — `vat done` shall succeed even when the target bullet has its own `[blocked-by:...]` marker.

## `vat config`

- [x] **CMD-CFG-001** — `vat config get user.name` shall print the value from the user config to stdout and exit 0, or exit 0 with no output if unset; exit 1 only on hard errors (I/O failure, unknown key).
- [x] **CMD-CFG-002** — `vat config get project.id` shall print the value from `backlog/vat.toml` to stdout and exit 0, or exit 0 with no output if unset; exit 1 only on hard errors (I/O failure, unknown key).
- [x] **CMD-CFG-003** — `vat config set user.name <value>` shall write the value to the user config, creating the file and parent directories if needed.
- [x] **CMD-CFG-004** — `vat config set project.id <value>` shall validate `<value>` as 3 ASCII alphanumeric characters (FMT-PFX-001).
- [x] **CMD-CFG-005** — `vat config set project.id <value>` shall abort with an error if any IDs in `backlog.md` or `backlog/.used-ids` use a different prefix.
- [x] **CMD-CFG-006** — `vat config set` shall reject keys other than `user.name`, `project.id`, and `sync.max_title_length` with an error.
- [x] **CMD-CFG-007** — `vat config get sync.max_title_length` shall print the effective title-length limit from `backlog/vat.toml` to stdout and exit 0: the configured value, or `120` when `[sync].max_title_length` is unset (FMT-CFG-004).
- [x] **CMD-CFG-008** — `vat config set sync.max_title_length <value>` shall accept only a non-negative decimal integer that fits the platform's `usize`; for any other value it shall abort with an error naming the key and shall not write to any file.
- [x] **CMD-CFG-009** — When `vat config set sync.max_title_length <value>` succeeds, the system shall write `[sync] max_title_length = <value>` to `backlog/vat.toml` as a TOML integer, creating the `[sync]` table when absent and preserving all other sections and keys (FMT-CFG-003).

## `vat completions <shell>`

- [x] **CMD-COMP-001** — `vat completions <shell>` shall write a shell completion script for `<shell>` to stdout and exit 0.
- [x] **CMD-COMP-002** — The supported shells shall be exactly `bash`, `zsh`, and `fish`; passing any of these values shall produce non-empty output, and any other shell (including `elvish` and `powershell`, which `clap_complete` itself supports) shall be rejected.
- [x] **CMD-COMP-003** — The `completions` subcommand shall not appear in the output of `vat --help`, nor as a completable subcommand in any generated completion script.
- [x] **CMD-COMP-004** — When `<shell>` is not a recognised shell name, the system shall exit with code 2 and print a usage error to stderr.
- [x] **CMD-COMP-005** — When writing the completion script to stdout fails, the system shall print an error to stderr and exit with code 2, except for a broken pipe, which shall terminate the command silently with exit code 0.

## Exit codes

- [x] **CMD-EXIT-001** — On success, every command shall exit with code 0.
- [x] **CMD-EXIT-002** — On user-facing errors (unknown ID, missing config, validation failure, version mismatch), every command shall exit with code 1.
- [x] **CMD-EXIT-003** — On internal errors (file IO failure, unexpected parse failure), every command shall exit with code 2.

## Out of scope for v1

- [D] **CMD-LOCK-001** — Concurrent-process locking on the backlog directory.
- [D] **CMD-FORCE-001** — `--force` overrides on guarded commands.
- [D] **CMD-DRYRUN-001** — `--dry-run` mode on mutating commands.
- [D] **CMD-INIT-ADOPT-001** — Adopting an existing `backlog.md` when `backlog/` is already present.
