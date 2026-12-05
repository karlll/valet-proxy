---
id: "ba2344a5-7d68-437f-aca6-eebf217c4125"
number: 24
title: "S3: reach valet from Docker Desktop and Apple container"
createdAt: "2026-12-05T09:40:28.984029Z"
updatedAt: "2026-12-05T09:50:38.172754Z"
assignees:
- "Claude Code"
categories:
- "spike"
- "config"
priority: "high"
order: 1
---

## Overview

Find out how a sandbox in Docker Desktop and one in Apple's `container` can reach valet on the Mac: through the existing loopback listener, a listener on a bridge address, or a Unix socket. M3's listener scope depends on the answer.

## Context

Not a milestone task: spike S3, run in M3's phase 1 (`docs/PLAN.md`, M3; PRD F1, F11, S8; decision D10 in `docs/architecture.md`). Karl named Docker Desktop and Apple `container` as the sandboxes to serve (2026-12-05). Report and code: `docs/spikes/s3-sandbox-reachability.md` and `docs/spikes/s3-sandbox-reachability/`.

Expected, unconfirmed:
- Docker Desktop forwards `host.docker.internal` to services bound to the Mac's `127.0.0.1`, so valet's current listener may serve containers once `host.docker.internal:<port>` is in `hosts` (Host check, F11). Then Docker needs no new listener.
- Apple `container` runs each container as a VM on a host-only network (typically `192.168.64.0/24`); the Mac's `127.0.0.1` is not reachable from it, so valet would need a listener on the bridge address, which may exist only while the container network is up.

Questions:
1. Docker: does a container reach valet on `127.0.0.1` through `host.docker.internal`? What `Host` does valet see; does listing it pass the check? Do streams arrive chunk by chunk, and does stopping the client close valet's upstream call?
2. Docker: is the Mac's `127.0.0.1` reachable from a container by that address (expected: no)?
3. Apple `container`: is the Mac's `127.0.0.1` reachable? Does a listener on the bridge address work, and does that address exist when no container runs (can valet bind it at login)?
4. Apple `container` and Docker: can a host Unix socket be passed into the container and used?

## Requirements

- Use the real `valet` binary (`cargo build`), with a stand-in upstream in the spike directory, so the Host check and streaming are valet's own. No OpenRouter calls.
- The Docker half is run by Claude (command line only). The Apple `container` half needs `container` installed (macOS 26+); a hand-check script for Karl in the report.
- Record results per question in the report; write a Verdict and what it means for M3's scope.
- Out of scope: any change to valet's code. If the verdict changes M3's scope, `docs/PLAN.md` changes in the same commit.

## Acceptance Criteria

- [x] Docker half run; results for questions 1, 2 and 4 (Docker) recorded, with commands and output.
- [ ] ~~Apple `container` half run~~: not run; skipped by Karl on 2026-12-05. The hand check stays in the report.
- [x] Report status `done` (for Docker), with a Verdict answering 1, 2, 4 for Docker; 3 and 4 open for Apple container, and the consequence for M3's listener scope.
- [x] `docs/PLAN.md` M3 matches the verdict: split into M3 (day to day, incl. Docker through loopback) and M4 (further listeners, started when a sandbox needs one), 2026-12-05 with Karl.

## Examples

From a container, once `host.docker.internal:18090` is in `hosts`:

```sh
docker run --rm curlimages/curl -sN http://host.docker.internal:18090/v1/chat/completions \
  -H 'Authorization: Bearer test' -d '{"model":"test/model","stream":true}'
```

## Implementation notes

Done 2026-12-05 for Docker Desktop 4.99.0. A container reaches valet's `127.0.0.1` listener through `host.docker.internal` once `host.docker.internal:<port>` is in `hosts`; streaming and cancellation work; a bind-mounted host Unix socket is visible but cannot be connected. Apple container not run (Karl: skip for now). `docs/PLAN.md`: M3 split into M3 (day to day) and M4 (further listeners); "until M3" for listeners and limits now says M4 in the README, architecture § 4 and D24, the config error and `upstream.rs` comments.