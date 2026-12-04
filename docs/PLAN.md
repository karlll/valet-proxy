# valet-proxy: milestone outline

*Last updated: 2026-12-03.*

The milestones in outline: goal, scope, exit criteria, and the decisions each still
needs. Each milestone gets a detailed plan in `plans/mN.md` (from
[`plan-template.md`](plan-template.md)) before any task is created. Settled decisions live
in [`architecture.md`](architecture.md) § 5, which wins over this outline.

The order is browser-first (D12): the riskiest mechanism is an agent in a browser tab,
inside a dedicated worker, calling a loopback address through CORS. M0 proves that end
to end; the PRD's milestones follow, renumbered M1–M3.

| PRD v2 | This outline |
|---|---|
| — | Spike S1, M0 |
| M1 working swap, M2 streaming/models/browsers | M1 (what M0 did not cover) |
| M3 controls | M2 |
| M4 hardening and packaging | M3 |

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

## M3: hardening and packaging

**Goal.** valet can serve sandboxes on other listeners safely and runs as a service.

**Scope.** Further listeners: interface address with TLS (rustls, S8), Unix socket (D10);
`allow_any_interface` (S7); body, header and duration limits, `Transfer-Encoding` checks
(S6); SIGHUP reload of clients, origins and key (F18); macOS Keychain key source (D13);
launchd and systemd units; `cargo install valet-proxy`.

**Exit criteria.**

- A scripted test cannot extract the key through any request, header or error path, on
  any listener.
- A SIGHUP that removes a client makes its token get 401 without a restart.
- valet starts under launchd (and systemd) from the documented unit.

**Decisions needed.**

- What SIGHUP does to in-flight streams of a removed client: let them finish (recommended).
- Keychain crate: `security-framework` (recommended).
- Whether valet installs its own service unit (`valet service install`) or the docs show it.
