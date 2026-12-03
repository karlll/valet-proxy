---
id: "e54ecbe2-16c7-4beb-92fa-0b69446717a6"
number: 1
title: "S1: loopback calls from a waos dedicated worker"
createdAt: "2026-12-03T19:11:36.441746Z"
updatedAt: "2026-12-03T19:11:36.441746Z"
assignees: []
categories:
- "spike"
- "cors"
priority: "high"
order: 1
---

## Overview

Find out whether an agent in waos, whose `fetch` calls run in the kernel worker (a dedicated worker), can make a preflighted, streamed chat call to a loopback server, from both `https://waos.computer` and `http://localhost:5173`. M0's browser exit criterion depends on the answer.

## Context

Not a milestone task: spike S1 in `docs/PLAN.md`, run before M0's plan (decision D12 in `docs/architecture.md`). The report, code and hand-check script are in `docs/spikes/s1-worker-loopback.md` and `docs/spikes/s1-worker-loopback/server.py`. The server's behaviour was already checked with curl on 2026-12-03 (see the report). What remains is the browser run, which only Karl can do, because Chrome's "Loopback network" permission prompt is involved.

## Requirements

- Run the hand check in the report: Part A (dev server) and Part B (waos.computer).
- Fill in the report's Results table and write the Verdict.
- If the verdict changes M0, update `docs/PLAN.md` (M0 scope or exit criteria) and, if a decision changes, `docs/architecture.md` § 5, in the same commit.
- Out of scope: any valet code. The spike server is throwaway.

## Acceptance Criteria

- [ ] Hand check by Karl, Part A: steps A1–A5 run and their results recorded.
- [ ] Hand check by Karl, Part B: steps B1–B5 run, with B1's (a)(b)(c) recorded.
- [ ] Report status `done`, with a Verdict that answers questions 1–4.
- [ ] `docs/PLAN.md` M0 matches the verdict.

## Examples

Streamed call, as run in a waos terminal:

```sh
fetch -i -X POST -H 'Authorization: Bearer spike-token' -H 'Content-Type: application/json' \
  -d '{"stream":true}' http://127.0.0.1:8080/v1/chat/completions
```