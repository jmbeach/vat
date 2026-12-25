---
name: backlog-sync
description: Sync local backlog/ changes to GitHub via a short-lived chore PR. Use when the user asks to "sync the backlog", "push backlog changes", "commit the backlog updates", "open a backlog PR", or similar. Creates a branch, commits changes, opens a PR in the backlog repo, squash-merges it, and returns to main. Skip if backlog/ is clean.
argument-hint: (no args)
allowed-tools: Bash, Read
---

# backlog-sync

Pushes pending `backlog/` changes to the **separate backlog repo** (`jmbeach/vat-backlog`) via a short-lived chore PR. `backlog/` is a git repo cloned inside the main project and is listed in `.gitignore` — it is NOT part of the main `jmbeach/vat` repo. All git operations in this skill run inside `backlog/` using `git -C backlog/` (or by `cd`-ing into it).

Always lands back on `backlog/`'s `main` when done.

## Flow

### 1. Check git state

```bash
git -C backlog/ status --porcelain
git -C backlog/ branch --show-current
```

If the backlog working tree is clean, tell the user `backlog/ is clean — nothing to sync` and stop.

There are no "other dirty files" to handle — this skill only operates inside `backlog/`. Changes to files outside `backlog/` are irrelevant here.

### 2. Confirm starting branch

Determine the backlog repo's main branch:

```bash
git -C backlog/ symbolic-ref --short refs/remotes/origin/HEAD | sed 's@^origin/@@'
```

(Fall back to `main` if that returns nothing.)

If not on the main branch, ask the user before proceeding.

If on main, pull first:

```bash
git -C backlog/ pull --ff-only
```

If `--ff-only` fails, surface the error and stop.

### 3. Create the branch

```bash
git -C backlog/ checkout -b "chore/backlog-sync-$(date +%Y%m%d-%H%M%S)"
```

### 4. Stage and commit

```bash
git -C backlog/ add -A
git -C backlog/ commit -m "chore: sync backlog"
```

Never pass `--no-verify`. Never use `--amend`.

### 5. Push

```bash
git -C backlog/ push -u origin HEAD
```

### 6. Open the PR

`gh` must run from inside `backlog/` to resolve the correct remote context:

```bash
cd backlog/ && gh pr create --title "chore: sync backlog" --body "Sync of local backlog/ changes."
```

Capture the PR URL.

### 7. Squash-merge

```bash
cd backlog/ && gh pr merge --squash --delete-branch
```

If it fails because CI checks are still pending, wait for them to finish and retry. If it is blocked on required reviews, a check failed, or it fails for any other reason, surface the error verbatim and stop. Do NOT use `--admin` or any force flag.

### 8. Confirm main is current

`gh pr merge --squash --delete-branch` already switches to main and deletes the local branch. Just confirm the pull is current:

```bash
git -C backlog/ pull --ff-only
```

### 9. Report

Tell the user:
- The PR URL (in `jmbeach/vat-backlog`).
- One-line summary of what changed.
- Confirmation that `backlog/` is back on main at the new HEAD.

## Safety guards

- Never `--no-verify` on commit or push.
- Never force-push.
- Never `--amend` an existing commit.
- Never `gh pr merge --admin`.
- Never `git reset --hard` or `git checkout --` to resolve issues — surface and ask.
- Do not run if a merge/rebase is in progress inside `backlog/`.
- Do NOT run any git commands against the outer `jmbeach/vat` repo — only `backlog/`.

## When NOT to invoke

- The user wants to commit something outside `backlog/` (use `/cbcp` or plain git).
- `backlog/` has an in-progress conflict resolution.
- The user wants a draft PR.

## Files this skill touches

Only the git state inside `backlog/` and the `jmbeach/vat-backlog` remote. Never touches the outer repo.
