# LLD: Single-entry and config commands

Covers every command other than `vat sync`. These are smaller — most are a parse, a single-line edit, and a write. See [backlog-format LLD](./backlog-format.md) for the file grammar and [sync LLD](./sync.md) for the structural-mutation command.

## Common machinery

All commands that read `backlog.md` first run the **version check**: parse the optional YAML frontmatter, and if `version` is greater than the CLI's supported major (currently 1), abort with the standard upgrade message before doing any other work.

All bullet-mutating commands (`start`, `block`, `unblock`, `done`) share a helper:

```
fn find_entry(id) -> (parsed_region, entry_index)
```

It loads `backlog.md`, parses the parsed region, and locates the task entry whose bullet has the given `[id]`. If not found, error with `unknown id: <id>` and exit non-zero with no writes.

After mutation, the helper serializes the parsed region back through the same emitter `sync` uses, so canonical marker order is preserved by construction.

## `vat init`

Usage: `vat init [<prefix>] [-y | --yes] [--agent-instructions | --no-agent-instructions]`.

`--yes` accepts the defaults: `init` never prompts and takes the default answer to every question. It works the same on a first run and a re-run.

| Question | Default |
|---|---|
| Repair a broken `vat.toml`? | yes |
| Add agent instructions? | no; `--agent-instructions` still adds them |
| Project prefix | the one existing IDs use; otherwise none, so it must be given as an argument |

With `--yes`, when a prefix is needed and has no default, error (exit 1): ``no project prefix given; run `vat init <prefix> --yes` ``. Nothing is written.

1. If `backlog/` exists, this is a **re-run**: skip steps 2–4 and follow [§ Re-running init](#re-running-init).
2. Determine project prefix: argument (`vat init <prefix>`) takes precedence; otherwise prompt interactively.
3. Validate prefix, before the agent-instructions prompt and before any write: exactly 3 ASCII alphanumeric chars (letters `a`–`z` case-insensitive, digits `0`–`9`; FMT-PFX-001 — store lowercase). Uses the `prefix` validator, not the Crockford suffix validator.
4. Create `backlog/`, write `backlog/vat.toml`, create `backlog/backlog.md` containing only a YAML frontmatter block with `version: 1`, create empty `backlog/.used-ids`, and write `backlog/README.md`.

   The initial `backlog.md` looks like:

   ```
   ---
   version: 1
   ---
   ```

   `backlog/README.md` is written from a static template baked into the binary via `include_str!` (`readme_template::BACKLOG_README_TEMPLATE` in `src/readme_template.rs`, sourced from `src/templates/README.md.tmpl`). `readme_template::render(prefix)` substitutes the literal `{prefix}` placeholder with the project prefix; `init` writes the rendered string. It explains:

   - What VAT is and where to get it (link to the project repo / install command).
   - The purpose of the `backlog/` directory and a one-line description of each file: `backlog.md`, `vat.toml`, `.used-ids`, `items/`.
   - The basic workflow: jot bullets in `backlog.md`, run `vat sync`, claim with `vat start`, complete with `vat done`.
   - That the README itself is not managed by VAT after init — users may edit or delete it freely.

   VAT writes the README only at init time. It is never read, validated, or rewritten by any subsequent command.
5. Offer the agent-instructions section (below). The question is asked after step 3 and before step 4, so interrupting it leaves nothing on disk; the section is written after step 4 succeeds.

### Agent instructions

`vat init` offers to add a section to the project's agent-instructions file, so agents know how to use the backlog (HLD Decision #8). Files are looked up in the current directory only, the same place `backlog/` is created.

**Is it already there?** The section starts with the marker line `<!-- vat:agent-instructions -->`. If `AGENTS.md` or `CLAUDE.md` contains the marker, there is nothing to offer: no prompt and no write, even with `--agent-instructions`. The marker is the only test. The text around it is the user's to edit, and VAT never updates or removes it.

**Which file?**

| Present | Target |
|---|---|
| Neither | create `AGENTS.md` |
| One of them | that file |
| Both, resolving to the same file (symlink) | that file, once |
| Both, as separate files | both files, one copy each |

**Whether to write:**

1. `--agent-instructions` → write, no prompt, with or without `--yes`.
2. `--no-agent-instructions` or `--yes` → don't write, no prompt, no note. Passing both `--agent-instructions` and `--no-agent-instructions` is a usage error.
3. No flag, and stdin and stdout are both terminals → prompt once, naming every target: `Add instructions for coding agents to AGENTS.md? [y/N] ` (or `... to AGENTS.md and CLAUDE.md? [y/N] `). Only `y` or `yes` (any case, surrounding whitespace ignored) means yes; Enter, end of input, or anything else means no.
4. No flag, otherwise → don't write, no prompt. Print to stderr: `note: agent instructions not added; run vat init --agent-instructions to add them`.

**How it is written.** The section is appended and every existing byte is preserved: the file is opened for append, never rewritten. One blank line separates it from existing content, adding a final newline first if the file lacks one. If the file already uses CRLF line endings, the section does too. Writes go through symlinks, so a symlinked file stays a symlink.

**Text.** Baked in from `src/templates/agent-instructions.md.tmpl`. `{prefix}` is the project prefix. `{title_limit}` is a sentence built from the effective `max_title_length` at the time of writing: ``Keep the title to {n} characters or fewer, not counting `[...]` tags; `vat sync` rejects longer ones and changes nothing.`` When the limit is `0`, it is `Keep the title short enough to scan.`

````markdown
<!-- vat:agent-instructions -->
## Backlog (VAT)

This project tracks tasks in `backlog/backlog.md` with
[VAT](https://github.com/jmbeach/vat). Use the `vat` commands below to change
a task's ID or status instead of editing its `[...]` markers by hand.

### Adding a task

Add a one-line `- ` bullet above the first `---` line that follows the file's
frontmatter, without an ID. {title_limit}
Put any further detail on indented lines directly under the bullet:

```
- rewrite the cache layer
    why: the LRU is thrashing on hot keys
    start with the session cache
```

Then run `vat sync`. It gives each new bullet a permanent ID such as
`[{prefix}-7k2]`, moves the indented lines into `backlog/items/<id>.md`, and
leaves a link to that file on the bullet. To add detail later, edit the item
file, or indent more lines under the bullet and sync again to append them.

### Working on a task

Read the bullet and its item file, if it has one, before starting.

- `vat start <id>`: claim the task. It fails if someone already has it.
- `vat block <id> <blocker-id>` / `vat unblock <id>`: mark a task as waiting on
  another, or clear that.
- `vat done <id>`: finish the task. This deletes the bullet and its item file,
  and unblocks tasks that were waiting on it.

`vat start` needs your name set once: `vat config set user.name <name>`.
VAT never runs git, so commit backlog changes yourself.
````

### Re-running init

When `backlog/` already exists, `vat init` changes nothing inside it except, with consent, a broken `vat.toml`:

1. Load `backlog/vat.toml`. If it is missing or invalid, follow [§ Repairing vat.toml](#repairing-vattoml). A file IO failure while reading `vat.toml` is an internal error instead (exit 2).
2. If a prefix was given and differs from `project.id` (case-insensitive), error: `backlog/ already exists with prefix <id>` (exit 1). A valid `project.id` is never prompted for.
3. Offer the agent-instructions section as above.
4. Print `backlog/ already initialized with prefix <id>` and exit 0.

### Repairing vat.toml

**What can be repaired.** Only a missing file or a missing or invalid `project.id`:

| Problem | Repair |
|---|---|
| File missing | create it with just `[project] id` |
| `[project]` missing or not a table; `id` missing, not a string, or not a valid prefix | set `project.id`, keeping every other section and key (FMT-CFG-003) |
| Not valid TOML | none |
| `[sync].max_title_length` invalid, or `[sync]` not a table | none, even if `project.id` is also broken |
| `backlog/backlog.md` missing | none: the directory is not recognizably a VAT backlog |

When there is no repair, error (exit 1): `backlog/ already exists but its vat.toml is missing or invalid; fix it by hand: <problem>`. `<problem>` drops its usual ``run `vat init` `` pointer, since that is the command that just failed.

Setting `project.id` re-serializes the file, so comments and formatting are not kept, as with `vat config set`.

**Which prefix.** Collect the prefixes of every ID in `backlog.md`'s parsed region and in `.used-ids` (absent counts as empty). A `backlog.md` with an unsupported version, or a malformed `.used-ids`, aborts with its usual error.

| Prefixes in use | No argument | `vat init <prefix>` |
|---|---|---|
| One | use it | must match (ignoring case), else `backlog/ already exists with prefix <id>` |
| Several | error: ``existing IDs use more than one prefix (bar, foo); run `vat init <prefix>` with the one to use`` | must be one of them, else the same error |
| None | ask, as in a first init (with `--yes`, the error above) | use it, once validated |

These errors exit 1 and write nothing.

**Consent.** With `--yes`, repair without asking. Otherwise, if stdin and stdout are both terminals, print the problem and ask once:

```
backlog/vat.toml not found.
Recreate it with prefix vat (from existing IDs)? [Y/n]
```

```
backlog/vat.toml [project].id must be a string.
Set project.id to vat (from existing IDs)? [Y/n]
```

`(from existing IDs)` appears only when the prefix was inferred. Enter, `y`, or `yes` (any case, surrounding whitespace ignored) means yes; end of input or anything else means no. Declining gives the "fix it by hand" error above and skips the agent-instructions question.

If no one can answer and `--yes` was not given, ask nothing, not even the prefix. Error (exit 1): ``backlog/ already exists but its vat.toml is missing or invalid: <problem>; run `vat init --yes` to repair it``.

**Then** continue with the re-run steps using the repaired config. Every question, including the agent-instructions one, is settled before the first write.

### Output and failure

On success stdout carries `repaired backlog/vat.toml` if it was repaired, then the init (or already-initialized) line and, if the section was written, `added agent instructions to <file>` for each file written. All are printed only once all writes have succeeded. If writing the section fails, a newly created `backlog/` is kept, since it is complete and valid; the error names the file and exits 2, and re-running `vat init` makes the offer again. A completed `vat.toml` repair is kept in the same way.

## `vat start <id>`

1. Resolve user.name from `~/.config/vat/config.toml`. If missing, error with `set user.name first: vat config set user.name <name>`.
2. `find_entry(id)`.
3. If the bullet has either `[in-progress]` or `[by:...]`, error: `<id> already claimed by <name>` (or `<id> already in progress` if only `[in-progress]` is present from a hand-edit).
4. Add both `[in-progress]` and `[by:<user.name>]` markers in canonical position.
5. Write the file back.

## `vat block <id> <blocker-id>`

1. Self-block guard: error if `id == blocker-id` (case-insensitive). This is a pure-argument check independent of file state, so it runs before any lookup — the error names the real mistake (the same id typed twice) even when that id is absent from the backlog.
2. `find_entry(id)`.
3. Verify `<blocker-id>` matches a **well-formed** bullet in the parsed region. The bullet must parse so the blocker id is known to be a valid `<3>-<3>` id before it is written into a `[blocked-by:...]` marker; a marker pointing at an id the emitter would reject must never be produced. Three outcomes, mirroring the target lookup in step 2:
   - a well-formed bullet carries the id → proceed;
   - a bullet's leading `[id]` marker matches but the bullet fails to parse → error describing the parse failure (not `unknown blocker`), so a plainly-present id is never reported as unknown (mirrors CMD-CC-004 for the target);
   - no bullet carries the id → error: `unknown blocker: <blocker-id>`.
4. If the entry already has `[blocked-by:<blocker-id>]` (same blocker), no-op (success) — no write.
5. Otherwise set `[blocked-by:<blocker-id>]` in canonical position, replacing any existing `[blocked-by:<other>]` (v1 supports a single blocker per task), and write.

## `vat unblock <id>`

1. `find_entry(id)`.
2. If no `[blocked-by:...]` marker present, no-op (success, exit 0).
3. Strip the marker. Write.

## `vat done <id>`

1. `find_entry(id)`.
2. Drop the matching **task entry in full** — its bullet line *and* the note lines that follow it (which is where the parsed-region grammar parks the blank line immediately following a bullet). Because the blank that separated neighbours lives in the *preceding* entry's notes, removing the whole entry leaves neighbours separated by a single blank and never produces a double blank at the seam. (The earlier "remove the bullet line and any following blank" phrasing describes the same observable result; removing the entry is how it is achieved.) `done` on a blocked task is allowed, so the entry's own `[blocked-by:...]` is irrelevant — the entry is gone regardless.
3. If `backlog/items/<id>.md` exists, delete it.
4. Append `<id>` to `.used-ids` if not already present (read the tombstone set first; skip the append when already recorded).
5. Walk the remaining parsed region; for every other **well-formed** bullet, if its `[blocked-by:...]` targets `<id>`, clear that marker and re-emit the bullet via `Bullet::serialize` (canonical order, FMT-MARK-004). Every other bullet — well-formed-but-unblocked or malformed (FMT-PARSE-006 inert) — passes through verbatim, so `done` touches only what it must. (Auto-unblock per HLD §5.)
6. Write `backlog.md` **last**, after the item-file delete and tombstone append. If a bookkeeping step fails the bullet is still present, so a re-run finds it and completes idempotently (item delete is a no-op once gone; the tombstone append is skipped once recorded).

Reuses the shared parse-mutate-emit machinery wired into `sync` by vat-v3k — `Bullet::parse`/`Bullet::serialize` plus the `ParsedRegion` view — rather than hand-rolling a serializer. The auto-unblock pass is the one place a `done` mutates more than the matching bullet line, but the mutation is bounded (only `[blocked-by:<id>]` markers, only on other entries) and falls naturally out of that machinery.

## `vat config get <key>`

- Supported keys: `user.name`, `project.id`, `sync.max_title_length`.
- `user.name` reads from global config; `project.id` and `sync.max_title_length` read from `backlog/vat.toml`.
- `sync.max_title_length` prints the *effective* value — the configured integer, or `120` when unset. Unlike the other keys it is never "unset" from a reader's point of view, because sync always enforces some limit (or `0`, disabled).
- Print the value to stdout and exit 0; for `user.name` and `project.id`, print nothing and exit 0 if unset (CMD-CFG-001/002). Exit 1 only on hard errors (unknown key, invalid config).

## `vat config set <key> <value>`

- `user.name`: writes to global config, creating `~/.config/vat/config.toml` and parent dirs if needed.
- `project.id`: writes to `backlog/vat.toml`. Validates the value (3 ASCII alphanumeric chars, FMT-PFX-001). Refuses if any IDs in `backlog.md` or `.used-ids` use the old prefix — changing prefix mid-project would orphan IDs. v1 has no escape hatch; if a user really needs to rewrite the prefix they can edit `vat.toml` directly.
- `sync.max_title_length`: writes `[sync] max_title_length = <n>` to `backlog/vat.toml` as a TOML integer, creating the `[sync]` table if absent and preserving every other section and key (FMT-CFG-003). `<value>` must be a non-negative decimal integer that fits `usize` (`0` disables the check); anything else (`-1`, `abc`, `1.5`, empty) is rejected with an error naming the key, and nothing is written. Like `project.id`, it requires an existing `vat.toml` (run `vat init` first). Because `vat.toml` is validated eagerly on load (FMT-CFG-005), `set` cannot repair an already-invalid value in the file — the user fixes that by hand, guided by the error.
- Other keys: error with `unknown config key: <key>`.

## v1 limits and non-behaviors

- **`vat done` on a blocked task is allowed.** No warning. The user accepted the work was done; the blocker arrow is removed by the auto-unblock pass anyway.
- **No cycle detection in `vat block`.** A → blocked-by → B → blocked-by → A is allowed. Markers are visible in the file; humans will notice. Detection can be added later.
- **`vat init` repairs only `vat.toml`.** It does not recreate a missing `backlog.md`, `.used-ids`, or `README.md` in an existing `backlog/`.
- **No file locking.** Two `vat` processes racing on the same repo can clobber each other's writes — same risk as two editors saving the same file. Resolution is post-hoc via git.
- **No `--force`, `--dry-run`, or other flags that override an invariant.** (`vat init`'s `--yes` and agent-instructions flags answer prompts; they override nothing.) Commands either succeed or refuse; users wanting to override invariants edit the underlying files by hand.

## Exit codes

- `0`: success (including no-op cases).
- `1`: user-facing error (unknown id, missing config, validation failure).
- `2`: internal error (file IO, parse failure that shouldn't happen).

## Decisions & alternatives

- **A re-run of `vat init` succeeds instead of erroring.** It is how existing projects get the agent instructions, and it fits the HLD goal that commands are safe to repeat. Considered a separate `vat agents` command (another command to learn for a one-time step). Scripts that relied on a second `vat init` failing will see exit 0.
- **`--yes` accepts defaults, as in `npm init -y`.** One flag covers unattended runs, including any question `init` gains later. Considered a repair-specific flag (`--repair`, `--fix`; solves one question only) and answering yes to everything (would edit the user's `AGENTS.md` unasked).
- **Repair defaults to yes, agent instructions to no.** Repair restores a VAT-owned file the project can't work without; the agent instructions edit a file that belongs to the user.
- **Separate `AGENTS.md` and `CLAUDE.md` each get a copy.** Every agent sees the instructions whichever file it reads. The cost is two copies the user keeps in step; considered `AGENTS.md` only, which agents that read only `CLAUDE.md` would miss. Once either file has the marker nothing more is offered, so a user who deliberately keeps one copy is not asked again.
- **Agent instructions are detected by marker, never updated.** Considered replacing the section between start and end markers on re-run; rejected because it would overwrite the user's edits to their own file.
- **Single blocker per task.** v1 supports one `[blocked-by:...]` marker. Multiple blockers were considered but add complexity to both the marker parser and the `done` auto-unblock pass with little benefit at this scale. Can be lifted later.
- **`vat done` deletes the item file rather than archiving it.** Aligns with HLD: git history is the record. Considered moving to `backlog/items/.archive/<id>.md` but that's a second source of truth that nothing reads.
- **`vat config set project.id` is guarded with no escape hatch.** Because IDs embed the prefix, changing it mid-project produces stale IDs in tombstones and in commit messages. The command refuses outright once any IDs are in use; users with a legitimate need can edit `vat.toml` by hand.
- **`vat unblock` is a no-op if not blocked.** Considered erroring; chose silent success because it's the more user-friendly behavior for a command that is essentially "ensure no blocker."
