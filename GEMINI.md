# GEMINI.md

Antigravity-specific rules supplementing `AGENTS.md` (which Antigravity loads alongside this file):

- **Sandbox (`run_command`)**: `bazel`, `gh`, and mutating `git` commands access `~/Library/Caches/`, `~/.config/gh/`, or `.git/` (mounted read-only in the sandbox). Call `run_command` with `BypassSandbox: true` directly for them instead of trying sandboxed first; keep read-only `git` (`status`, `log`, `diff`, `show`, `grep`) and plain workspace inspections sandboxed.
- **Issue subagents (`invoke_subagent`)**: Pass `Workspace: "share"` so each issue subagent gets its own git worktree (`"inherit"` shares the parent working tree).
- **Worktree cleanup (`manage_subagents`)**: Run `bazel clean --expunge` in a subagent's worktree before `manage_subagents(Action: "kill")`, as `kill` deletes the `share`/`branch` workspace immediately.
- **Dirty roles (`docs/clean-room.md`)**: Built-in `research` subagents are read-only and workspace-scoped; spawn dirty investigators and reviewers with `self` (or `define_subagent` with `EnableWriteTools: true`) working in `../volya-engine-dirty`, never `research`.
