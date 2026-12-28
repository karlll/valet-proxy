# valet-proxy: milestone outline

*Last updated: 2026-12-27.*

The milestones in outline: goal, scope, exit criteria, and the decisions each still
needs. Each milestone gets a detailed plan in `plans/mN.md` (from
[`plan-template.md`](plan-template.md)) before any task is created. Settled decisions live
in [`architecture.md`](architecture.md) § 5, which wins over this outline.

The order is browser-first (D12): the riskiest mechanism is an agent in a browser tab,
inside a dedicated worker, calling a loopback address through CORS. M0 proves that end
to end; the PRD's milestones follow, renumbered M1–M3. The PRD's last milestone,
hardening and packaging, was split in two on 2026-12-05 after spike S3: M3 for running
valet day to day, M4 for further listeners, started when a sandbox needs one.

| PRD v2 | This outline |
|---|---|
| — | Spike S1, M0 |
| M1 working swap, M2 streaming/models/browsers | M1 (what M0 did not cover) |
| M3 controls | M2 |
| M4 hardening and packaging | M3 (day to day) and M4 (further listeners) |

## Spike S1: loopback calls from a waos dedicated worker (#1)

**Question.** When an agent in waos makes a `fetch` to `http://127.0.0.1:8080` from a
dedicated worker:

1. Does Chrome show the "Loopback network" permission prompt, and on which page?
2. Once granted, does the preflight and the streamed `POST` succeed from the worker,
   from both `https://waos.computer` and `http://localhost:5173`?
3. Does an error response with CORS headers (a 401) reach the worker's code as a status,
   not a network error?
4. Does aborting the `fetch` close the connection promptly?

**Method.** A throwaway server (a few dozen lines, any language) that answers the
preflight as the PRD specifies, returns a fake SSE stream, and logs connections.
Report in `docs/spikes/s1-worker-loopback.md`.

**Verdict (done 2026-12-03):** the design holds. The worker's `fetch` triggers Chrome's
prompt and waits for the answer; preflight, streaming, readable 401s and abort all work
from both origins. M0 stands as written. M1's setup documentation adds: grant Loopback
network before starting an agent, and a blocked permission looks like a dead proxy.
Details in the report.

## M0: one streamed chat call from waos — done 2026-12-03

**Goal.** An agent in waos completes a streamed chat call through valet, holding only a
proxy token; the OpenRouter key never leaves the proxy.

**Scope.**

- Cargo project, crate `valet-proxy`, binary `valet`; `valet --config <path>`.
- Config loading for one listener, `[upstream]`, `[cors]` and one `[[client]]`, with the
  load-time rules that apply to them (architecture § 4).
- Key from `key_env` or `key_file` (D13), held in a secret type (S1); fail closed (S10).
- Pipeline steps 1–5 and 9 (architecture § 2): `Host` check, `Origin` check, preflight,
  fixed paths, token check, forward.
- `POST /v1/chat/completions`, streamed (SSE) and passed through untouched; upstream call
  cancelled when the client disconnects (F7).
- Outgoing headers built from the allowlist (architecture § 3); CORS headers on every
  response to an allowed origin, errors included.
- Request body read in full up to a fixed size cap (D4).
- Refused origins and preflights logged at `info`, with origin, method and headers.

**Exit criteria.**

- An agent in waos, from both `http://localhost:5173` and `https://waos.computer`,
  completes a streamed chat call; with a wrong token it reads the 401, not a network error.
- Scripted tests: a preflight from an allowed origin gets the PRD's headers; one from
  another origin gets 403 with no CORS headers; `Host: evil.example` gets 421; a 401 to
  an allowed origin carries `Access-Control-Allow-Origin`.
- An aborted streamed request stops the upstream call (test against a mock upstream).
- The key appears in no response, header or log line in these tests.

**Decisions:** all settled on 2026-12-03: D20 (an in-process fake upstream for tests),
D21 (OpenAI error format), D8 (the `x-stainless-*` list, taken from the `openai` npm
package). Detailed plan: [`plans/m0.md`](plans/m0.md).

## M1: local programs and the full API surface — done 2026-12-04

**Goal.** Local programs and SDKs work against valet for every v1 endpoint, streamed and
not, with upstream errors passed through faithfully.

**Scope.** Non-streaming chat; `GET /v1/models` (F3); `POST /v1/responses`, streamed and
not (D14); error mapping to 502/504 (F8); attribution headers from config (D5, F12);
`valet token new <name>` (prints the token once and its hash); 421 body naming the
expected address (D11); setup documentation, including the OpenRouter credit limit (D3)
and Chrome's Loopback network permission (grant it before starting an agent; a blocked
or pending permission looks like a dead proxy; spike S1).

**Exit criteria.**

- The OpenAI Python SDK, with only `base_url` and a proxy token changed, completes
  streamed and non-streamed chat calls and a Responses API call.
- An upstream 4xx/5xx reaches the client with its status and body; an unreachable
  upstream gives 502, a timeout 504, both in OpenAI error format.
- `/v1/models` lists the upstream models.

**Decisions:** settled on 2026-12-03: D22 (`/v1/models` unfiltered, query passed
through), D23 (`valet token new` prints a block; `valet_` + 64 hex), D24 (timeouts
10 s / 600 s / 120 s idle), D25 (SDK check script + demo). OpenRouter's Responses API is
stateless (`store: true` and `previous_response_id` get a 400), so it is forwarded like
chat and the README says to resend the conversation. Detailed plan:
[`plans/m1.md`](plans/m1.md).

## M2: controls — done 2026-12-04

**Goal.** Several named clients, each limited to its origins, models and request rate,
with redacted structured logs.

**Scope.** Multiple `[[client]]`s; per-client origins (F15, D7); model allowlist with
the extras rules (D1), covering chat and Responses requests; `/v1/models` filtered by
allowlist; per-client rate limit with its headers (D9); structured `tracing` logs with
token name, origin, model, status, latency (S3, S9, D15).

**Exit criteria.**

- A request for a model outside the allowlist gets 403, also when it hides in `models`;
  `plugins` or `:online` without permission get 403.
- A browser token used without its origin gets 403; a local token used with one gets 403.
- The 61st request in a minute for a 60/min client gets 429 with `retry-after`.
- The key appears in no log line at any level (test that greps captured logs).

**Decisions:** settled on 2026-12-04: D27 (`*` patterns on the id without suffix),
D28 (one `extras` list: `web_search`, `nitro`, `plugin:<id>`, `tool:<type>`), D29 (every
non-`function` tool type is a paid built-in), D30 (token bucket per client), D31
(`[log] format`, text or JSON), D32 (`/v1/models` filtered: the one rewritten response),
D33 (fail closed at the known cost places; unknown top-level fields pass), D34 (`models`
required, `origins` default `[]`, no `model` → 403). Detailed plan:
[`plans/m2.md`](plans/m2.md).

## Spike S3: reaching valet from Docker Desktop and Apple container (#24)

**Question.** How do the two sandboxes Karl wants to serve, Docker Desktop and Apple
`container`, reach valet: through the loopback listener, a bridge-address listener, or
a Unix socket?

**Verdict (2026-12-05, Docker half only):** a Docker Desktop container reaches valet's
`127.0.0.1` listener through `host.docker.internal`, once `host.docker.internal:<port>`
is in `hosts`; streaming and cancellation work. A host Unix socket mounted into a
container is visible but cannot be connected. So Docker needs no new listener, TLS or
socket. The Apple container half was not run (Karl: skipped for now); it is the only
known case for a further listener and starts M4 when taken up. Report:
[`spikes/s3-sandbox-reachability.md`](spikes/s3-sandbox-reachability.md).

## M3: running valet day to day — done 2026-12-05

**Goal.** valet runs as a service, serves Docker Desktop containers, and picks up client
changes without a restart.

**Scope.** Docker Desktop through the loopback listener (S3): `host.docker.internal`
in `hosts`, documented, with a test that the Host check accepts it; SIGHUP reload of
clients, origins and key (F18); launchd and systemd unit files with README steps; the crate ready to publish (`cargo install valet-proxy`):
license, metadata, `cargo publish --dry-run` passes. Publishing is Karl's.

**Exit criteria.**

- A Docker Desktop container makes a streamed chat call through valet.
- A SIGHUP that removes a client makes its token get 401 without a restart.
- valet starts under launchd (and systemd) from the documented unit.

**Decisions:** settled on 2026-12-05: D35 (MIT license), D36 (SIGHUP reload), D37
(service units as files plus README steps), D38 (`host.docker.internal` opt-in in
`hosts`). Detailed plan: [`plans/m3.md`](plans/m3.md).

**Not in M3.** The macOS Keychain key source (D13) was taken out on 2026-12-05 (Karl)
and waits for a later milestone. When it is taken up, its first step is a spike (S2):
the `security-framework` crate or the `/usr/bin/security` tool, given that an unsigned,
rebuilt binary may be prompted again and that under launchd nobody may be there to
answer.

## M4: further listeners

**Goal.** valet can serve sandboxes that cannot reach the Mac's loopback, such as Apple
`container` or a machine on the LAN, safely. Started when such a sandbox is needed;
Apple container first runs the rest of spike S3 (its hand check is in the report).

**Scope.** Further listeners: an interface or bridge address, optionally with TLS
(rustls, S8), a Unix socket (D10) if S3 finds a user for it; `allow_any_interface`
(S7); body, header and duration limits, `Transfer-Encoding` checks (S6), which needs
valet's own accept loop (axum's `serve` sets no header-read timeout and no connection
cap); the key-leak test on every listener.

**Exit criteria.**

- A scripted test cannot extract the key through any request, header or error path, on
  any listener.
- A sandbox on a further listener makes a streamed chat call; a slow or oversized
  request on it is cut off.

**Decisions needed** (recommendations from M3's phase 1, 2026-12-05):

- Plain HTTP on a non-loopback address: allowed, with a startup warning.
- A listener address that does not exist yet at startup (a bridge that appears with
  the first container): retry, or fail with a clear message (S3's step C4 decides).
- Limits as documented constants, not configuration (headers 64 KiB, 10 s for the
  headers, 60 s for the body, 512 connections per listener).
- Unix socket mode `0600` by default; a stale socket is removed only if nothing answers.
- TLS key file must be `0600`; a new certificate needs a restart.

## M5: the git relay — done 2026-12-28

Does not depend on M4. Serves waos #180.

**Goal.** git in waos clones from the public git hosts through valet, each client within
its own repositories. One valet serves inference and git. The relay passes pushes too, but
pushing from waos waits for M6, which keeps the login out of waos (D52, changed
2026-12-28).

**Scope.** F20–F27, S13–S16: `[upstream]` and `[git]` each optional; the `/git/…` paths
with their preflights; `X-Valet-Token`; `git_read` and `git_push`; the public-address
check and the redirect rule; streaming both ways; `text/plain` errors; a separate rate
limit; `valet init`; built binaries in releases; README and the key-leak test for git.

**Exit criteria.**

- From `https://waos.computer` in Chrome, a public repository is cloned from GitHub. (A
  push from waos moved to M6, 2026-12-28.)
- Automated tests, without the internet: a clone and a push pass through; refused are a
  wrong or missing token, a wrong origin, an unlisted host, a repository or right the
  client lacks, an address that is not public (directly and by DNS), a redirect to another
  host, and a path that is not git's.
- Cloning a repository of over 200 MB does not make valet's memory grow with the pack.
- An existing config loads unchanged and its clients get no git access; a git-only config
  starts without an OpenRouter key.
- The OpenRouter key appears in no git response, log line or request to a git host.

**Decisions:** settled on 2026-12-27: D41–D50 and D52. Checked the same day in waos's git
spike (waos `docs/spikes/git.md`, "Through valet"), in Node and in Chrome: git sends
`http.<url>.extraHeader` on every request and follows a rewritten redirect; it sends one
host's login to another unless each host has its own helper (D52). Detailed plan:
[`plans/m5.md`](plans/m5.md).

## M6: git tokens held by valet

**Goal.** A client uses git with the owner's rights, within its own limits, without ever
having the host's token. Comes before rig gets push rights (D42).

**Scope.** F28, S17: `[[git.credential]]` (D51), reload, redaction of the hosts' token
formats, and the key-leak test for these tokens.

**Exit criteria.**

- rig in waos pushes to an allowed repository with no GitHub token in waos, and is
  refused on another repository that the same token could reach. `valet init` can set
  up such a login (taken over from M5, 2026-12-28).
- The token appears in no response, error or log line.

**Decisions needed:**

- Which credential applies when several patterns match.
- Whether a held token may be used for a client's broad `git_read` pattern, which would
  open every private repository the token can read, or only where the config says so.
