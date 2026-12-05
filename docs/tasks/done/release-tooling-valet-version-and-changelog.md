---
id: "b1479cec-d9ce-4440-b20b-7d564bb7807a"
number: 32
title: "Release tooling, valet --version and CHANGELOG"
createdAt: "2026-12-05T17:37:45.958926Z"
updatedAt: "2026-12-05T17:42:05.951919Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "packaging"
priority: "medium"
order: 1
---

## Overview

Make the version come from one place and a release a single command (D40): `valet --version`, a hand-written `CHANGELOG.md`, and `cargo-release` configured to bump, update the changelog, commit and tag without pushing or publishing.

## Context

Not part of a milestone plan. Settled with Karl on 2026-12-05 as D40 (`docs/architecture.md` § 5). Today the version is only `version = "0.1.0"` in `Cargo.toml` (and `Cargo.lock`); there is no `--version`, no changelog and no git tag. Followed by #33 (cut v0.2.0), which runs the release this card sets up.

Existing code: `src/main.rs` has `USAGE`, `enum Command { Help, Serve, TokenNew }` and `parse_args`; `tests/cli.rs` runs the binary (`fn valet()`, e.g. `help_exits_0`). `cargo-release` is not installed: `cargo install cargo-release` (a maintainer tool, not a crate dependency).

## Requirements

- `src/main.rs`: `-V` and `--version` print `valet <version>` from `env!("CARGO_PKG_VERSION")` and exit 0; listed in `USAGE`.
- `CHANGELOG.md` in Keep a Changelog form: an intro line ("This project follows semantic versioning; see D40"), `## [Unreleased]` summing up what valet does today (everything from M0 to M3 and #31, written for users: endpoints, per-client controls, logging, reload, service units, Docker Desktop, token command), and a link reference `[Unreleased]: https://github.com/karlll/valet-proxy/commits/main`.
- `release.toml` for cargo-release:
  - `tag-name = "v{{version}}"`, `publish = false`, `push = false`, `allow-branch = ["main"]`, `pre-release-commit-message = "Release {{version}}"`;
  - `pre-release-replacements` on `CHANGELOG.md`: `## [Unreleased]` → `## [Unreleased]` plus `## [{{version}}] - {{date}}`, and the `[Unreleased]:` link → a compare link `{{tag_name}}...HEAD` plus `[{{version}}]:` for the tag. The first release has no previous tag, so its link points at the tag's tree.
- `Cargo.toml`: `CHANGELOG.md` added to `include`.
- `tests/cli.rs`: `version_prints_the_crate_version` (`-V` and `--version`).
- `tests/changelog.rs`: `CHANGELOG.md` has `## [Unreleased]`. If it has any released heading `## [x.y.z]`, the newest one equals `CARGO_PKG_VERSION`, so a version changed outside cargo-release fails, and its section is not empty.
- `README.md`: a short "Versions" section: semver, what it covers (command line, config format, HTTP behaviour, JSON log fields), the library API not covered, `valet --version`, link to `CHANGELOG.md`. `src/lib.rs` crate doc says the library API is internal to the binary and not under semver.
- `CLAUDE.md` and `docs/workflow.md`: a changelog line under "Unreleased" for every user-visible change, in the same commit; "Releasing": `cargo release <patch|minor|major|x.y.z>` (dry run), then `--execute`; pushing the tag and publishing are Karl's.
- Out of scope: doing a release (next card); pushing; publishing; CI.

## Acceptance Criteria

- [x] `valet --version` and `valet -V` print `valet 0.1.0`; `version_prints_the_crate_version` passes.
- [x] `tests/changelog.rs` passes on the current tree, and fails when `Cargo.toml` says `0.2.0` while the changelog has no `## [0.2.0]` (checked by hand once, noted in implementation notes).
- [x] `cargo release 0.2.0` (dry run, no `--execute`) shows the bump, the changelog replacements and tag `v0.2.0`, and changes nothing; its output goes in the implementation notes.
- [x] `cargo package --list` includes `CHANGELOG.md`.
- [x] Standard gates pass: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Implementation notes

- `src/main.rs`: `Command::Version` for `-V`/`--version`, prints `valet {CARGO_PKG_VERSION}`; in `USAGE`. `valet --version` and `valet -V` print `valet 0.1.0`.
- `release.toml`: the link replacement for later releases (compare `$1...{{tag_name}}`, with the previous tag captured from the `[Unreleased]:` compare link) comes **before** the first-release one (tree link), because the first-release one writes a line the other would match. Each has `min = 0`, so exactly one applies. Checked in a throwaway clone: `cargo release 0.2.0 --execute` gave commit "Release 0.2.0" and annotated tag `v0.2.0`, and then the `cargo release 0.3.0` dry run produced `[Unreleased]: …/compare/v0.3.0...HEAD` and `[0.3.0]: …/compare/v0.2.0...v0.3.0`. `tests/changelog.rs` passed on the release commit.
- `tests/changelog.rs` hand check: Cargo.toml at 0.2.0 with a changelog whose newest release is `## [0.1.0]` fails (`left: "0.1.0" right: "0.2.0"`), and an empty newest section fails. **Gap:** while the changelog has no released heading at all (the state until #33), a hand-bumped Cargo.toml passes, because the test has no released version to compare with. This is as the Requirements specify ("If it has any released heading"). From the first release on, the check is complete.
- Dry run `cargo release 0.2.0` on a clean tree (it refuses an uncommitted tree):
  ```
     Upgrading valet-proxy from 0.1.0 to 0.2.0
     Replacing in CHANGELOG.md
   ## [Unreleased]
  +## [0.2.0] - 2026-12-05
  -[Unreleased]: https://github.com/karlll/valet-proxy/commits/main
  +[Unreleased]: https://github.com/karlll/valet-proxy/compare/v0.2.0...HEAD
  +[0.2.0]: https://github.com/karlll/valet-proxy/tree/v0.2.0
    Publishing valet-proxy
  DEBUG cargo_release::steps::tag] creating git tag v0.2.0
  warning: aborting release due to dry run; re-run with `--execute`
  ```
  The working tree was unchanged and no tag was created. The "Publishing valet-proxy" line is printed whatever the config says. In cargo-release 1.1.7, `steps/publish.rs` filters out packages with `publish = false`, and `ops::cargo::publish` returns before running `cargo publish`.
- `cargo package --list` includes `CHANGELOG.md`. cargo-release 1.1.7 is installed with `cargo install`.
- Also: `CLAUDE.md` and `docs/workflow.md` now list `CHANGELOG.md` among the root files and have a "Releasing" section. The default tag message, "chore: Release valet-proxy version 0.2.0", is kept.

## Examples

```text
$ valet --version
valet 0.1.0
```

```toml
# release.toml
tag-name = "v{{version}}"
publish = false
push = false
allow-branch = ["main"]
pre-release-commit-message = "Release {{version}}"
```