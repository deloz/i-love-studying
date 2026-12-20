## First Principles

- Read the existing implementation before changing code.
- Keep changes scoped to the user's request.
- Prefer existing traits, builders, modules, and error types over new abstractions.
- Do not add TODOs, stubs, placeholder implementations, speculative APIs, or backwards compatibility shims.
- Do not make commits, comments, stage changes, push branches, or open PRs unless the user explicitly asks.
- Do not discard user changes.

## Repository Map

- `crates/ils-domain` (`#![forbid(unsafe_code)]`): pure models (`Arc<str>`, `Arc<[T]>`), config, URLs, parsers, progress, scheduler policy, catalog view helpers, tray summary.
- `crates/ils-storage`: OS paths, atomic config writes, buffered rotating log store, Windows DPAPI helper, `SessionVault` (`session_cookies.dat`).
- `crates/ils-engine` (`#![forbid(unsafe_code)]`): event-driven `StudyEngine` (`recv_deadline`), `ArcSwap<UiSnapshot>`, coalesced `UiWakeup`, two-stage auth verification, non-blocking sync/playback/bridge dispatch.
- `crates/ils-bridge` (`#![forbid(unsafe_code)]`): loopback HTTP control bridge (`127.0.0.1:17863..17865`) with lock-free snapshot reads and clean `BridgeHandle::shutdown`.
- `crates/ils-platform`: Linux display detection (`EmbeddedX11` / `CompanionWayland` / `Headless`), zero-poll single-instance IPC, Windows/Unix system tray.
- `crates/ils-webview`: cross-platform WebView host (WebView2, WKWebView, WebKitGTK X11/Wayland), `assets/agent.js`, callback-free `ApiDispatchQueue` (`apiAck`), cookie vault sync.
- `crates/ils-ui` (`#![forbid(unsafe_code)]`): pure native `gpui 0.3.0` views, `gpui::canvas` WebView bounds slot, memoized course cache, dynamic `ActivityGuard`s.
- `crates/ils-app` (package/binary `i-love-studying`): process entrypoint wiring platform backends, lifecycle hooks, and shutdown.
- `xtask`: `cargo xtask check-test-layout` and `cargo xtask check`.

## Fast Loop

- Review the diff, push only when authorized, and monitor GitHub PR CI for
  the exact PR head SHA. Let CI build and test.
- Run local builds or tests only when explicitly requested. For focused
  debugging, use `cargo nextest run --locked --profile local -p <crate> [filter]`
  with incremental compilation on.

## Efficient Investigation

- Reuse instructions and unchanged source already in context. Read the relevant
  sections of linked documents, not every document for every task.
- Use the repository map below to narrow searches to the owning crate or test
  target. Read complete relevant constructs; widen only when needed.
- Check actual signatures and existing test conventions before writing examples
  or smoke programs, rather than discovering APIs through compiler errors.
- Keep commands and edits on the intended worktree. Confirm the language server
  indexes it before trusting references; empty results outside its workspace
  are not proof of no callers. Inspect native/WASM branches explicitly.
- Request only decision-relevant output. Recover missing diagnostic context from
  truncated output rather than dumping or fetching the entire log again.

## Error Handling

- Do not use `String` as an error type for new fallible APIs;
- Workspace clippy lints forbid `unwrap`, `expect`, `todo`, and `unimplemented`.
- Tests are linted too: `indexing_slicing` and `panic_in_result_fn` apply in test code, so index with `.get(..)`, and do not assert in a test that returns `Result`.
- Prefer `?` and meaningful error conversions.

## Documentation

- Keep examples current with actual APIs, constants, module paths, and feature flags; mark examples `no_run` when they require external credentials or services.
- Do not document integrations, features, constants, or crate paths without checking the code and manifests.
- Keep root README, crate READMEs, and crate-level Rust docs consistent when changing public-facing behavior.


## Style

- Module docs state the module's purpose in at most three paragraphs and include
  one short example when there is a public entry point. No headers, tables,
  history, or rhetorical phrasing.
- Item docs state the contract, inputs, outputs, errors, and caller invariants.
  Allow one sentence of non-obvious rationale. No issue numbers, bug narratives,
  or comparisons with other providers.
- Inline comments explain a non-obvious why in one or two sentences. Delete
  restated code, control-flow narration, and design discussions.
- Use short sentences and no em-dashes. Keep true `# Safety` and `# Panics`
  sections. Doc examples must compile with current APIs; use `no_run` for
  credentials, network access, or services.
- Move needed design rationale to the crate's CONTRACT.md or README, checking
  for and merging existing coverage rather than duplicating it.
- Follow local naming, module layout, and test patterns.
- Test modules are sibling files, never inline blocks: write
  `#[cfg(test)] mod tests;` and put the body in `foo/tests.rs` (for `foo.rs`)
  or `tests.rs` beside `mod.rs`/`lib.rs`. `cargo xtask check-test-layout`
  enforces this in CI.
- Avoid unrelated refactors.
- Prefer the cleanest implementation.
- Break things if the result is better.

## Merging

`main` merges through a merge queue, and `gh pr merge` is refused here with
or without `--squash`, `--auto` or `--delete-branch`. When the owner has
approved merging that PR and its required checks have passed, add it to the
queue:

```bash
gh api graphql \
  -f query='mutation($id: ID!) { enqueuePullRequest(input: {pullRequestId: $id}) { mergeQueueEntry { position state } } }' \
  -f id="$(gh pr view <number> --json id -q .id)"
```

The queue runs its own checks and squash-merges some minutes later. Confirm
with `gh pr view <number> --json state,mergedAt` before reporting it merged.
