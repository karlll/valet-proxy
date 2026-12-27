---
id: "844d0b12-4620-44a1-9978-140549bc4c8b"
number: 44
title: "M5: Built binaries in releases"
createdAt: "2026-12-27T19:38:11.866602Z"
updatedAt: "2026-12-27T19:38:11.866602Z"
assignees: []
categories:
- "m5"
- "packaging"
priority: "medium"
order: 9
---

## Overview

Let people without Rust install valet (D50).

## Context

Plan: docs/plans/m5.md, section T9 and the design parts plan choice 10, and D40 and D50 in architecture § 5. Depends on: nothing.
`scripts/release.sh` checks, runs `cargo release` and, with `--publish`, pushes, publishes the crate and creates the GitHub release. rig's `/Users/karl/Projects/rig/scripts/release.sh` and `third-party-notices.py` do the same job for rig. There is no CI.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- First check that the static Linux build works: `reqwest`'s TLS (aws-lc-rs) needs a C
  toolchain, and it reads the system's CA certificates. If it does not work, stop and
  settle an alternative with Karl.
- `scripts/release.sh`: build `aarch64-apple-darwin` here and `x86_64-unknown-linux-musl`
  in a pinned Docker image, before the tag; pack each with README, LICENSE and
  `THIRD-PARTY-NOTICES.txt`; write `SHA256SUMS`; `--publish` uploads them to the GitHub
  release.
- The notices: adapt rig's `scripts/third-party-notices.py`.
- Out of scope: notarising, Homebrew, Windows, Linux on arm64.

## Acceptance Criteria

- [ ] A dry run makes both archives. The Linux binary runs `--version` in an empty Debian
      container, and with `ca-certificates` installed relays an `ls-remote` from GitHub.
- [ ] The macOS binary runs from the unpacked archive.
- [ ] Publishing twice does not fail on files already uploaded.
- [ ] Standard gates pass.