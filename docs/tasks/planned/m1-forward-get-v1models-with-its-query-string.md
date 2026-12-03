---
id: "46a54f97-6bfe-4d38-8552-7d7c6ef78b02"
number: 10
title: "M1: Forward GET /v1/models with its query string"
createdAt: "2026-12-03T20:43:51.083473Z"
updatedAt: "2026-12-03T20:43:51.083473Z"
assignees: []
categories:
- "m1"
- "upstream"
priority: "high"
order: 2
---

## Overview

Serve `GET /v1/models` by forwarding it to OpenRouter's model list, unfiltered (D22), so
SDKs and agents can discover models through valet (F3).

## Context

Plan: docs/plans/m1.md, section T2. Depends on #9.
Builds on the shared forwarder and `Endpoint` from T1. Decision D22 (unfiltered, query passed through); plan choice 2.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/upstream.rs`: `MODELS` endpoint (`reads_body: false`); for it, `forward` reads no body, sends no `Content-Type`, and appends the client's query string to the upstream URL.
- `src/lib.rs`: `ROUTES` gains `("/v1/models", GET)` → `upstream::models`. A token is required, as on every route.
- `tests/common/mod.rs`: the fake upstream serves `GET /api/v1/models` and records the query string.
- Out of scope: filtering (M2).

## Acceptance Criteria

- [ ] `tests/models.rs`: `GET /v1/models` with a token returns the fake upstream's list unchanged; upstream saw `GET /api/v1/models` with the real key and no body.
- [ ] `GET /v1/models?category=programming` reaches upstream with `category=programming`.
- [ ] Without a token → 401; `POST /v1/models` → 404; a preflight for `GET /v1/models` → 204.
- [ ] `tests/no_key_leak.rs` gains a `/v1/models` scenario and still passes.
- [ ] Standard gates pass.