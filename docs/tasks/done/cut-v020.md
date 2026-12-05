---
id: "ce4829c5-03e9-4312-9cdd-201107535abc"
number: 33
title: "Cut v0.2.0"
createdAt: "2026-12-05T17:37:46.047082Z"
updatedAt: "2026-12-05T20:44:47.391207Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "packaging"
priority: "medium"
order: 2
---

## Overview

Release the current state of valet as 0.2.0, tagged `v0.2.0`, with the tooling from the previous card (D40).

## Context

Not part of a milestone plan. Settled with Karl on 2026-12-05 (D40): the first official version is 0.2.0, on a release commit made by cargo-release, not on the current 0.1.0 commit. Depends on #32 (release tooling, `valet --version`, CHANGELOG). Pushing the tag and publishing to crates.io are outward-facing and Karl's.

## Requirements

- `CHANGELOG.md`: the "Unreleased" section reviewed by Karl as the 0.2.0 notes before the release.
- `cargo release 0.2.0` (dry run), then `cargo release 0.2.0 --execute`: commit "Release 0.2.0" with `Cargo.toml` and `Cargo.lock` at 0.2.0 and the changelog's `## [0.2.0] - 2026-…` section, tagged `v0.2.0` (annotated).
- Out of scope: `git push` and `cargo publish` (Karl's; the commands are given to him).

## Acceptance Criteria

- [x] `git describe --tags --exact-match HEAD` prints `v0.2.0` on the release commit.
- [x] On that commit `valet --version` prints `valet 0.2.0`; `cargo test` (including `tests/changelog.rs`) and the standard gates pass.
- [x] `cargo publish --dry-run` passes on the tag.
- [x] Hand check by Karl: the changelog's 0.2.0 section reads right, then he runs `git push origin main v0.2.0` (and `cargo publish` if he wants).

## Implementation notes

- Karl reviewed the Unreleased section as the 0.2.0 notes on 2026-12-05 ("Reviewed ok"); before the release the README dropped its Documentation section for a Changelog link (`38e800d`, `a7270a2`).
- Claim committed first (`968fde4`), since cargo-release refuses a dirty tree. Dry run as in #32; then `cargo release 0.2.0 --execute --no-confirm`: commit `6512bc0` "Release 0.2.0" (CHANGELOG.md, Cargo.toml, Cargo.lock), annotated tag `v0.2.0` ("chore: Release valet-proxy version 0.2.0").
- On `6512bc0`: `git describe --tags --exact-match HEAD` → `v0.2.0`; `valet --version` → `valet 0.2.0`; all 21 test binaries pass (incl. `tests/changelog.rs`), clippy and fmt clean; `cargo publish --dry-run` packages and verifies 0.2.0 ("aborting upload due to dry run").
- Karl pushed `main` and `v0.2.0` to origin and published 0.2.0 to crates.io on 2026-12-05.

## Examples

```text
$ git log --oneline -1
abc1234 (HEAD -> main, tag: v0.2.0) Release 0.2.0
$ valet --version
valet 0.2.0
```