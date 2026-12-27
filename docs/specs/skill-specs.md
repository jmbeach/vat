# EARS Specs: The `vat` skill

Requirements for what is specific to the `vat` skill as an implementation: binary-first delegation, the fidelity contract, nested-repo detection, the atomicity guard, the atomic claim loop, and per-command terminal preconditions. See [skill LLD](../llds/skill.md). The command and format behavior the skill shares with the binary is specified in the `FMT-*`, `SYNC-*`, and `CMD-*` segments, not here.

Throughout: a **nested-repo backlog** is one where `backlog/.git` exists (the backlog is its own git repository); otherwise the backlog is tracked by the outer project repo. The binary is unaware of the distinction and never runs git; only the skill detects it and runs the atomic claim loop. A **mutating command** is any command that writes a file under `backlog/`: `sync`, `start`, `block`, `unblock`, `done`, and the **project-config sets** `config set project.id` and `config set sync.max_title_length`. Of these, the **claim-loop commands** — `sync`, `start`, `block`, `unblock`, `done` — run the full atomic claim loop; the project-config sets are excluded from the loop (concurrent config edits are out of scope) and instead commit and push once (see § project-config sets).

Status: `[x]` implemented, `[ ]` active gap, `[D]` deferred.

## Binary-first delegation

- [x] **SKILL-BIN-001** — Before performing a requested operation, the skill shall test whether the `vat` binary is available on `PATH` (e.g. via `command -v vat`); when it is available the skill shall delegate the operation to the binary, and when it is not available the skill shall execute the corresponding prose procedure.
- [x] **SKILL-BIN-002** — When the `vat` binary is available, the skill shall delegate by running exactly one binary invocation per requested operation (`vat sync`, `vat start <id>`, `vat block <id> <blocker-id>`, `vat unblock <id>`, `vat done <id>`, `vat init [<prefix>] [--yes] [--agent-instructions | --no-agent-instructions]`, `vat config get <key>`, `vat config set <key> <value>`) and shall report the binary's result (its stdout/stderr, surfacing a non-zero exit as the error).
- [x] **SKILL-BIN-003** — For any requested operation and backlog state, the file state produced by delegating to the binary shall be byte-identical to the file state the skill's prose procedure would produce (both implement the same `FMT-*`/`SYNC-*`/`CMD-*` specs).
- [x] **SKILL-BIN-004** — While the backlog is a nested repo and the `vat` binary is available, the skill shall still perform nested-repo detection, the atomicity guard, the atomic claim loop, and the terminal-precondition checks itself, substituting `vat <command>` for every local file-mutation step (the loop's mutate step and the guard's local-edit-only fallback); the binary shall never run `git`.
- [x] **SKILL-BIN-005** — When the `vat` binary is not available, the skill shall behave exactly as specified by the prose procedures and the other `SKILL-*` specs, with no change to file or git behavior.

## Fidelity and file boundary

- [x] **SKILL-IMPL-001** — The skill shall implement the same EARS specs (`FMT-*`, `SYNC-*`, `CMD-*`) as the Rust binary; for any input it processes without running the atomic claim loop, the skill shall produce file state byte-identical to the binary's.
- [x] **SKILL-IMPL-002** — The skill shall write only to the VAT-owned file set (`backlog/backlog.md`, `backlog/items/<id>.md`, `backlog/.used-ids`, `backlog/vat.toml`, `backlog/README.md` at init, and the user config file), plus the agent files `AGENTS.md` / `CLAUDE.md` when `init` adds the agent-instructions section, and shall run `git` only from inside `backlog/`.

## `init` and agent instructions

- [x] **SKILL-INIT-001** — When running `init` and no agent file contains the marker (CMD-INIT-011), the skill shall use the user's stated preference about the section if there is one, and otherwise shall ask the user before running the command.
- [x] **SKILL-INIT-002** — If no user is available to answer, then the skill shall not add the section and shall report that it was not added.
- [x] **SKILL-INIT-003** — When the `vat` binary is available, the skill shall pass the answer as `--agent-instructions` or `--no-agent-instructions`.
- [x] **SKILL-INIT-004** — If the binary rejects those flags as a usage error, then the skill shall run `vat init [<prefix>]` without them only when `backlog/` does not exist, and shall add the section, if wanted, by the prose procedure. This and SKILL-INIT-009 are the only exceptions to SKILL-BIN-002's single invocation.
- [x] **SKILL-INIT-005** — `SKILL.md` shall contain the agent-instructions template text and the `backlog/README.md` template text (CMD-INIT-006) verbatim.
- [x] **SKILL-INIT-006** — The skill shall leave its changes to agent files uncommitted.
- [x] **SKILL-INIT-007** — When running `init` and `vat.toml` has a repairable problem (CMD-INIT-023), the skill shall tell the user the problem and the prefix it would use, and shall repair only if the user agrees or has already asked for the repair.
- [x] **SKILL-INIT-008** — If no user is available to answer, then the skill shall not repair `vat.toml` and shall report the problem.
- [x] **SKILL-INIT-009** — When the user agrees and the `vat` binary is available, the skill shall run `vat init [<prefix>] --yes`, adding `--agent-instructions` if the user also wants the section; if the binary rejects `--yes` as a usage error, the skill shall repair by the prose procedure.
- [x] **SKILL-INIT-010** — The skill shall leave a repaired `vat.toml` uncommitted, including when the backlog is a nested repo, and shall tell the user to commit it.

## Nested-repo detection

- [x] **SKILL-DETECT-001** — When `backlog/.git` exists (as a directory, or as a file in the submodule/worktree case), the skill shall run claim-loop commands through the atomic claim loop (`SKILL-LOOP-*`) and the project-config sets through their single-push path (`SKILL-CFG-*`).
- [x] **SKILL-DETECT-002** — When `backlog/.git` does not exist, the skill shall edit files in place and perform no git operations, exactly as the binary does.
- [x] **SKILL-DETECT-003** — The skill shall recognize a nested-repo backlog by filesystem layout only (`backlog/.git`); no configuration key or flag shall select or override this.
- [x] **SKILL-DETECT-004** — `config get` (non-mutating) and `init` (which changes nothing in an existing `backlog/` except a broken `vat.toml`) shall never run the atomic claim loop, whether or not the backlog is a nested repo.

## Atomicity guard

- [x] **SKILL-GUARD-001** — While the backlog is a nested repo, when a mutating command starts, the skill shall evaluate the atomicity guard before mutating any file: the `backlog/` working tree is clean (no modified, staged, or untracked files) AND, after a `git fetch`, `HEAD` is an ancestor of the remote-tracking branch (`@{u}`).
- [x] **SKILL-GUARD-002** — While the backlog is a nested repo, when the atomicity guard is satisfied, the skill shall run a claim-loop command inside the atomic claim loop (reusing the guard's fetch as the first refresh's fetch), and shall run a project-config set through its single-push path (§ project-config sets).
- [x] **SKILL-GUARD-003** — While the backlog is a nested repo, if the `backlog/` working tree is dirty or `HEAD` has commits the remote-tracking branch lacks, then the skill shall fall back to a local edit: apply the command's file changes exactly as the binary would, perform no `git commit`/`reset`/`push`, and report that the change was not pushed together with the reason (uncommitted changes, or unpushed local commits).
- [x] **SKILL-GUARD-004** — While the backlog is a nested repo, if `@{u}` does not resolve (no configured upstream, or detached `HEAD`), then the skill shall abort with the raw git error (exit semantics of CMD-EXIT-002) and shall not mutate any file.
- [x] **SKILL-GUARD-005** — While the backlog is a nested repo, if the guard's `git fetch` fails (unreachable remote, auth failure), then the skill shall abort with the raw git error (exit semantics of CMD-EXIT-002) and shall not mutate any file.

## Atomic claim loop

- [x] **SKILL-LOOP-001** — While the backlog is a nested repo with the atomicity guard satisfied, every claim-loop command shall run the sequence refresh → re-read → terminal-precondition check → mutate → commit → push, with every git command run from inside `backlog/`.
- [x] **SKILL-LOOP-002** — The loop's refresh shall be `git fetch` followed by `git reset --hard` to the remote-tracking branch.
- [x] **SKILL-LOOP-003** — The loop's commit shall stage all `backlog/` changes and use the command's fixed commit message: `vat sync`, `vat start <id>`, `vat block <id> <blocker-id>`, `vat unblock <id>`, or `vat done <id>`. (The project-config sets are not claim-loop commands; their commit message is specified by SKILL-CFG-001.)
- [x] **SKILL-LOOP-004** — When the loop's push succeeds, the skill shall report success and stop (first push wins).
- [x] **SKILL-LOOP-005** — If the loop's push is rejected as `rejected`/`non-fast-forward` (contention), then the skill shall not rebase or merge; it shall `git reset --hard` to the remote-tracking branch and re-run the decision from scratch on the refreshed state.
- [x] **SKILL-LOOP-006** — Between contention retries, the skill shall wait an exponentially increasing backoff with random jitter, and shall cap retries at a fixed maximum attempt count.
- [x] **SKILL-LOOP-007** — If the maximum attempt count is exhausted by contention, then the skill shall report a user-facing error (exit semantics of CMD-EXIT-002) stating the command lost the race after the configured attempts.
- [x] **SKILL-LOOP-008** — If the loop's push fails for any non-contention reason (network, auth, quota), then the skill shall fail fast: surface the raw git error without consuming a retry (exit semantics of CMD-EXIT-002).
- [x] **SKILL-LOOP-009** — When `sync` re-runs after a contention retry, the skill shall recompute id assignment against the refreshed `backlog.md` and `.used-ids`; ids assigned in a discarded attempt impose no constraint on the re-run.
- [x] **SKILL-LOOP-010** — When a claim-loop command's mutate step leaves the `backlog/` tree byte-identical (e.g. `sync` with nothing to assign or extract), the skill shall report `unchanged` and shall make no commit and no push.

## Terminal preconditions

- [x] **SKILL-TERM-001** — The loop shall evaluate the command's terminal precondition on the refreshed state before mutating; when it is satisfied, the loop shall stop without mutating or pushing.
- [x] **SKILL-TERM-002** — When `start <id>` finds the task on refreshed state already claimed by any user, the skill shall report `lost claim: <id> already claimed by <name>` and stop as a user-facing error (consistent with CMD-START-002; the loop never produces a self-claimed refreshed state, because a rejected claim is reset away).
- [x] **SKILL-TERM-003** — When `done <id>` finds no task with `<id>` on refreshed state and `<id>` is present in `backlog/.used-ids`, the skill shall stop reporting success (already done); the success guarantees removal only — no retroactive tombstoning or unblocking of out-of-band deletions.
- [x] **SKILL-TERM-004** — When `done <id>` finds no task with `<id>` on refreshed state and `<id>` is absent from `backlog/.used-ids`, the skill shall abort with `unknown id: <id>` (per CMD-CC-002).
- [x] **SKILL-TERM-005** — When `unblock <id>` finds the task on refreshed state with no `[blocked-by:...]` marker, the skill shall stop reporting success.
- [x] **SKILL-TERM-006** — When `block <id> <blocker-id>` finds the task on refreshed state already carrying `[blocked-by:<blocker-id>]` for the same blocker, the skill shall stop reporting success.
- [x] **SKILL-TERM-007** — `sync` shall have no terminal precondition; it shall always proceed to mutate on refreshed state.
- [x] **SKILL-TERM-008** — Terminal preconditions shall not replace a command's local validation; a validation failure on refreshed state (e.g. `unknown id`, `unknown blocker`, or a `sync` title-length violation per SYNC-LEN-002) shall abort the command without retrying.

## Project-config sets: `config set project.id` / `config set sync.max_title_length` (single push, no claim loop)

Concurrent re-prefixing or limit changes are out of scope; the project-config sets do not run the contention loop. Their local validation (`project.id`: `CMD-CFG-004` format, `CMD-CFG-005` no mixed prefixes; `sync.max_title_length`: `CMD-CFG-008`) applies before any of the below.

- [x] **SKILL-CFG-001** — While the backlog is a nested repo with the atomicity guard satisfied, a project-config set `config set <key> <value>` (`<key>` is `project.id` or `sync.max_title_length`) shall not run the claim loop; the skill shall edit `vat.toml`, commit with `vat config set <key> <value>`, and push once, and shall not refresh, reset, or re-decide on any push outcome.
- [x] **SKILL-CFG-002** — While the backlog is a nested repo, if a project-config set's single push is rejected or fails for any reason, the skill shall fail fast with the raw git error (exit semantics of CMD-EXIT-002); it shall not retry.
- [x] **SKILL-CFG-003** — When a project-config set `config set <key> <value>` finds `<key>` already equal to `<value>` in `vat.toml` (for `sync.max_title_length`, an explicitly configured value; an unset key equal only by default still writes), the skill shall succeed without writing, committing, or pushing.
