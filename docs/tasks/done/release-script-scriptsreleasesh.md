---
id: "f7f45540-7e28-44d8-9914-d25bc2ece232"
number: 35
title: "Release script: scripts/release.sh"
createdAt: "2026-12-19T18:37:29.494521Z"
updatedAt: "2026-12-19T18:39:38.143474Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "packaging"
priority: "medium"
order: 1
---

## Overview

`cargo release` bumps, dates the changelog, commits and tags, but runs no checks, and the
steps after it (push, `cargo publish`, a GitHub release) are typed by hand. Add one script
that does the whole release.

## Context

Not part of a milestone plan. Asked for by Karl in a Claude Code session (2026-12-19):
a release script similar to `scripts/release.sh` in waos, with tags `vX.Y.Z`.

- `release.toml` (cargo-release) stays the engine; D40 is amended for `--publish`.
- `tests/changelog.rs` checks the version against the changelog.
- `.herald.json` links to the GitHub release page.

## Requirements

- `scripts/release.sh <patch|minor|major|X.Y.Z> [--publish]`, and `--publish` alone for
  the version tagged at HEAD.
- Only plain `X.Y.Z` versions and `vX.Y.Z` tags are accepted.
- Refuses when not on `main`, with a dirty tree, behind `origin/main`, or with nothing
  under `[Unreleased]`. Runs the four gates and `cargo package` before the bump.
- Nothing leaves the machine without `--publish`, which pushes `main` and the tag, runs
  `cargo publish` and creates the GitHub release from the changelog section; steps already
  done are skipped.
- Prints the `herald publish` command, does not run it.
- D40, `docs/workflow.md`, `CLAUDE.md` and the comment in `release.toml` updated.
- Out of scope: CI, prebuilt binaries.

## Acceptance Criteria

- [x] In a throwaway clone with a local origin and stubbed `cargo publish`, `gh` and
      `curl`: a release makes the commit and the tag `vX.Y.Z` and pushes nothing
- [x] There, `--publish` pushes and publishes, and a rerun skips what is done
- [x] There, each refusal above leaves the repository unchanged
- [x] `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`,
      `cargo fmt --check` pass

## Examples

`scripts/release.sh minor` on 0.2.0 commits `Release 0.3.0` and tags `v0.3.0`.

## Implementation notes

- `scripts/release.sh`; D40, `docs/workflow.md`, `CLAUDE.md`, `release.toml` updated.
- `cargo package --locked` instead of `cargo publish --dry-run` before the bump, since the
  version is then still the published one.
- `main` and the tag are pushed atomically; crates.io is asked through its sparse index.
- Release notes join wrapped list items, since GitHub shows newlines as line breaks.
- The herald command names app and link: the installed herald ignored `.herald.json`.
- Tested in a throwaway clone with stubs. The real `cargo publish` and `gh release create`
  first run at the next release.