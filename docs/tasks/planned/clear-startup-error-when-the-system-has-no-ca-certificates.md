---
id: "8fce0090-e85c-430a-a140-da38ad259a43"
number: 46
title: "Clear startup error when the system has no CA certificates"
createdAt: "2026-12-28T13:54:35.217803Z"
updatedAt: "2026-12-28T13:54:35.217803Z"
assignees: []
categories:
- "standalone"
- "upstream"
priority: "medium"
order: 11
---

## Overview

With no CA certificates on the system, valet panics at startup instead of saying what is
missing. Make it a normal startup error that names the fix.

## Context

Not part of a milestone plan. Found while checking the static Linux build for #44 (M5 T9,
docs/plans/m5.md Log, 2026-12-28): in a Debian container without `ca-certificates`,
`valet` with a git-only config printed `valet listening` and then

```
thread 'main' panicked at src/upstream.rs:72:10:
TLS backend initializes: reqwest::Error { kind: Builder, source: General("No CA certificates were loaded from the system") }
```

- `upstream::client` (`src/upstream.rs`) and `git::connect::client` (`src/git/connect.rs`)
  both `.expect("TLS backend initializes")`; `AppState::new` (`src/lib.rs`) calls them.
- reqwest's `rustls` feature verifies through `rustls-platform-verifier`, which on Linux
  reads the system store; it fails to build the client when the store is empty.
- D50 (2026-12-28): the system's certificates stay, not bundled roots (webpki-roots).
- Fail closed (CLAUDE.md): stopping is right; only the panic and its message are wrong.

## Requirements

- Both client constructors return `Result`, and `AppState::new` (or a step before it in
  `src/main.rs`) passes the error up, so `valet` exits 1 before `valet listening`.
- The message names the cause and the fix, e.g. `cannot set up TLS: no CA certificates
  were found on this system; install them (Debian, Ubuntu: apt install ca-certificates)`.
- Reload (SIGHUP) builds no new clients, so it is unaffected; check that it stays so.
- `test_client` may keep its `expect`.
- Out of scope: bundling certificates, a config setting for a CA file.

## Acceptance Criteria

- [ ] With no CA certificates, `valet` exits 1 with the message above and no panic, and
      prints no `valet listening`. Hand check (no test can empty the system store):
      the Linux binary from `scripts/build-dist.sh --no-notarize` in `debian:stable-slim`.
- [ ] With certificates, startup is as before (existing tests).
- [ ] `CHANGELOG.md` has a line under "Fixed".
- [ ] Standard gates pass: `cargo build`, `cargo test`,
      `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Examples

```
$ docker run --rm --platform linux/amd64 -v "$PWD/linux":/v debian:stable-slim sh -c \
    'mkdir -p /root/.config/valet && cp /v/valet.toml /root/.config/valet/ && HOME=/root /v/valet'
valet: cannot set up TLS: no CA certificates were found on this system; install them (Debian, Ubuntu: apt install ca-certificates)
```