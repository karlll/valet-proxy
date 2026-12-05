---
id: "e86144d9-2db5-4e4d-8ebe-8d990463a77a"
number: 29
title: "M3: Crate ready to publish, MIT licensed"
createdAt: "2026-12-05T09:56:56.977293Z"
updatedAt: "2026-12-05T09:56:56.977293Z"
assignees: []
categories:
- "m3"
- "packaging"
priority: "medium"
order: 5
---

## Overview

Make `valet-proxy` publishable to crates.io under the MIT license (D35), so
`cargo install valet-proxy` works once Karl publishes it (plan choice 7).

## Context

Plan: docs/plans/m3.md, section T5. Depends on: nothing.
Decision D35: MIT. `Cargo.toml` has `name = "valet-proxy"`, a `[[bin]] valet`, and no `license`, `repository` or `include` yet; there is no `LICENSE` file. The git remote is `https://github.com/karlll/valet-proxy`. Plan choice 7: the package holds only `src/**`, `Cargo.toml`, `Cargo.lock`, `README.md`, `LICENSE`. Publishing itself is Karl's (an outward-facing step); this task only makes it possible.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `LICENSE`: the MIT text, `Copyright (c) 2026 Karl Larsaeus`.
- `Cargo.toml`: `license = "MIT"`, `repository`, `readme`, `keywords`, `categories`,
  and `include = ["src/**", "Cargo.toml", "Cargo.lock", "README.md", "LICENSE"]`.
- `README.md`: "Install": `cargo install valet-proxy` (once published) or
  `cargo install --git https://github.com/karlll/valet-proxy`; the binary is `valet`.
- Out of scope: publishing (Karl's), release automation.

## Acceptance Criteria

- [ ] `cargo package --list` shows only the `include` list's files.
- [ ] `cargo publish --dry-run` passes.
- [ ] `cargo install --path .` puts a working `valet` in `~/.cargo/bin` (checked with
  `valet --help`).
- [ ] Standard gates pass.