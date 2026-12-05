---
id: "e86144d9-2db5-4e4d-8ebe-8d990463a77a"
number: 29
title: "M3: Crate ready to publish, MIT licensed"
createdAt: "2026-12-05T09:56:56.977293Z"
updatedAt: "2026-12-05T15:10:36.473096Z"
assignees:
- "Claude Code"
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

- [x] `cargo package --list` shows only the `include` list's files.
- [x] `cargo publish --dry-run` passes.
- [x] `cargo install --path .` puts a working `valet` in `~/.cargo/bin` (checked with
  `valet --help`).
- [x] Standard gates pass.

## Implementation notes

- `LICENSE`: MIT, `Copyright (c) 2026 Karl Larsaeus`.
- `Cargo.toml`: `license`, `repository`, `readme`, `keywords` (openrouter, proxy, llm, openai, api-key), `categories` (command-line-utilities, web-programming::http-server), `include` as planned.
- `cargo package --list`: the five `include` entries' files (`Cargo.lock`, `Cargo.toml`, `LICENSE`, `README.md`, the 12 files of `src/`) plus the two cargo always adds, `.cargo_vcs_info.json` and `Cargo.toml.orig`.
- `cargo publish --dry-run`: packaged 18 files (58.5 KiB compressed), verified build passes, "aborting upload due to dry run". It warns "ignoring test … not included" once per `tests/*.rs`; expected, the tests stay out by plan choice 7. `cargo search valet-proxy` found no crate of that name.
- `cargo install --path .` replaced `~/.cargo/bin/valet`; `valet --help` prints the usage.
- README: quick start step 1 is now "Install" (crates.io, `--git`, `--path .`; `cargo build --release` as the alternative); examples call `valet` rather than `target/release/valet`; "Run as a service" points to step 1; a "License" section.
- All four gates pass.