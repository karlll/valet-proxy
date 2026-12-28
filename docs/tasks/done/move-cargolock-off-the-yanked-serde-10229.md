---
id: "58df2c4e-ee4f-4164-9749-980481491f3b"
number: 48
title: "Move Cargo.lock off the yanked serde 1.0.229"
createdAt: "2026-12-28T19:14:48.369587Z"
updatedAt: "2026-12-28T19:16:29.761686Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "packaging"
priority: "high"
order: 1
---

## Overview

Cargo.lock pins serde, serde_core and serde_derive 1.0.229, which crates.io has yanked.
Move them to 1.0.230 before the 0.3.0 release.

## Context

Not part of a milestone plan. Found by `cargo package` in `scripts/release.sh minor`
(2026-12-28), which warned that the three are yanked. Nothing else in Cargo.toml changes.

## Requirements

- `cargo update -p serde` (moves serde, serde_core, serde_derive to 1.0.230); no other
  package changes.
- Out of scope: other updates.

## Acceptance Criteria

- [x] Cargo.lock has serde 1.0.230 and nothing else changed.
- [x] `cargo package --locked` warns about no yanked package.
- [x] Standard gates pass: `cargo build`, `cargo test`,
      `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Implementation notes

- `cargo update -p serde`: serde, serde_core, serde_derive 1.0.229 -> 1.0.230; nothing else in Cargo.lock. No CHANGELOG line: no change a user sees.