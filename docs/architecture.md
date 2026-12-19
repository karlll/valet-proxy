# valet-proxy: architecture and decisions

*Covers: M3. Last updated: 2026-12-05.*

This document holds the design and every settled decision. When it disagrees with
[`PRD.md`](PRD.md) or [`PLAN.md`](PLAN.md), this document and the current milestone plan
win. Parts not yet built are marked *(planned)*.

## 1. Shape

One async Rust process, `valet`, from the crate `valet-proxy`. It accepts OpenAI-style
requests carrying a proxy token, checks them, swaps the token for the OpenRouter key and
streams the upstream response back unchanged. No database; one TOML config file.

```mermaid
flowchart LR
  c["Client<br/>(local program, browser tab, sandbox)"] --> L["Listener<br/>127.0.0.1:8080 by default"]
  L --> P["Request pipeline<br/>(§2)"]
  P -->|"Bearer OpenRouter key"| U["OpenRouter<br/>fixed base URL"]
  U -->|"byte stream, untouched"| P
  K[("Key source<br/>key_env | key_file")] --> P
```

## 2. The request pipeline

Every request passes the checks in this order (PRD S12). Each refusal ends the request
before the next check runs; nothing reaches upstream until all have passed.

In the code: steps 1–3 are `pipeline::front` (`src/pipeline.rs`), one function so the
order is visible in one place; step 4 is the router built from `ROUTES` (`src/lib.rs`);
step 5 is `pipeline::auth`, a route layer, so it runs only on matched routes; steps 7 and
9 are `upstream::forward` (`src/upstream.rs`), shared by every route through an
`Endpoint` (upstream path, whether a body is read). Step 9's time limits are
`upstream::Timeouts` (D24), held in `AppState`. Step 6 is in `pipeline::auth`, right
after the token matched. The policy part of step 7 is `policy::Policy::check_body`
(`src/policy.rs`; one `Policy` per client, built with the config and held in `Live`), which
`forward` runs on the parsed body for chat and Responses; the bytes go upstream as the
client sent them. Step 8 is `ratelimit::Limiter` (`src/ratelimit.rs`, one bucket per
client, held in `AppState`), which `forward` asks for a token after step 7.

## 2a. Reload

What a reload replaces (D36) — the config, the key and the policies — is one `Live`
value (`src/lib.rs`) behind a lock in `AppState`. `front` takes the current `Arc<Live>`
once and puts it in the request's extensions; `auth` and `forward` read it from there,
so a request sees one config from start to end, and a stream holds its `Live` until it
ends. `AppState::reload` swaps in a new `Live` and reconfigures the limiter in place
(buckets kept by client name, capped at the new rate); the new `Live` keeps the running
`[[listen]]` and `[log]`, which only a restart changes. The HTTP client and the
timeouts are outside `Live` and never reload.

`AppState::reload_from_file` is what SIGHUP does: the startup path — `config::load`,
`key::load` — then `AppState::reload`, logged (`config reloaded` at `info`, a `needs a
restart` line at `warn` per table in `Reloaded::needs_restart`). If loading fails, the
running `Live` stays and the startup error text is logged at `error`: it names the file
and the config key, never key material. The binary (`src/main.rs`) installs the SIGHUP
handler before serving (so a SIGHUP never ends valet) and calls `reload_from_file` from
a task beside `axum::serve` that stops with the server. The reload rules are in § 4.

The service units in `packaging/` (D37) run `valet --config <path>` and reload with
SIGHUP: a launchd user agent `local.valet` and a systemd user unit.

`pipeline::access_log`, the outermost layer, writes one line per request at `info`:
method, path, origin, client, model, status, latency (S9). The client comes from a
`ClientName` response extension (`auth`), the model from `RequestedModel` (`forward`,
the body's `model` string clipped to 120 characters, set as soon as the body parses, so
refusals carry it too; `-` otherwise). `[log] format` picks text or one flat JSON
object per line with the same fields (D31). No header value but `Origin`, and no body
text, is ever logged (S3, D15).

A refusal before step 7 leaves the request body unread. Closing the connection with
unread bytes makes the kernel send a TCP reset, and the client can lose the refusal
(a network error instead of a readable 401). So `drain::drain_unread` (`src/drain.rs`),
a layer around the whole pipeline, notices a body that nothing read and reads and drops
up to 64 KiB of it, for at most 1 s, before the response goes out (D26). The bytes are
never parsed, forwarded or logged. It changes no check and no status.

| # | Check | Refusal | Notes |
|---|---|---|---|
| 1 | `Host` is one of the listener's `hosts` | 421; body names the expected address | Skipped on Unix socket listeners (D10) |
| 2 | `Origin`, if present, is in `[cors].origins` | 403, no CORS headers, logged at `info` | Absent `Origin` = non-browser client |
| 3 | `OPTIONS` preflight → answered here | Any refused preflight: 403, no CORS headers (D6) | No token, no body, no upstream call |
| 4 | Path and method are on the fixed list | 404 | `/v1/chat/completions` (POST), `/v1/responses` (POST), `/v1/models` (GET; query string passed through, D22) |
| 5 | `Authorization: Bearer <token>` matches a client | 401, OpenAI error format | SHA-256 of the token (`token::sha256_hex`, which `valet token new` also uses, D23), compared in constant time |
| 6 | Client's origin rule (F15) | 403 `origin_not_allowed`, with CORS headers, logged at `info` | Browser token only with one of its origins; local token (`origins = []`) only without one |
| 7 | Body read in full up to the size cap (4 MiB), then checked (D4); chat and Responses then against the client's policy | 413 / 400; 403 `model_not_allowed` or `extra_not_allowed`, 400 `invalid_request` for a wrong shape; policy refusals logged at `info` (client, code, refused name) | Must be a JSON object. `model` required (D34); it and every `models` entry match the client's patterns (D27); suffixes, `plugins`, `web_search_options` and non-`function` tool types need `extras` (D28, D29); other fields pass (D33) |
| 8 | Rate limit (D9, D30) | 429 `rate_limit_exceeded` + `retry-after`, logged at `info` | Token bucket per client, in memory (`src/ratelimit.rs`); only a request that passed steps 1–7 takes a token. Chat and Responses after the body check, `/v1/models` before the upstream call |
| 9 | Forward upstream | 502 on proxy-side failure or no connection within 10 s; 504 if no response headers within 600 s; for `/v1/models`, 502 `upstream_invalid_response` if a 200 is not a JSON object with a `data` array or is over 16 MiB (logged at `warn`, without the body) | Response streamed back untouched (D2), except a 200 from `/v1/models`: read whole and its `data` reduced to the entries whose `id` the client may call, other fields kept in order (D32); client disconnect drops the upstream call (F7); more than 120 s without a body chunk cuts the response, logged at `warn` (D24) |

Every response to an allowed origin, errors included, carries
`Access-Control-Allow-Origin: <origin>`, `Vary: Origin` and `Access-Control-Expose-Headers`.

valet's own error bodies (D21, `ApiError` in `src/error.rs`) end with a newline, so a shell
prompt after `curl` or `fetch` does not overwrite them. Upstream bodies pass unchanged.

## 3. Header handling

**Outgoing to OpenRouter**, built from scratch rather than copied:

- `Authorization: Bearer <OpenRouter key>`
- `Content-Type` from the client (not on `GET /v1/models`, which has no body)
- `HTTP-Referer` and `X-Title` from `[upstream] referer` and `title`, each only if set
  (D5). Startup checks that `referer` is an `http(s)` URL and both are printable ASCII.

Everything else the client sent is dropped: `Authorization`, `Cookie`, `Origin`,
`Referer`, `HTTP-Referer`, `X-Title`, `X-Api-Key`, `x-stainless-*`, hop-by-hop headers.
An allowlist of forwarded headers, not a denylist of stripped ones. The HTTP client
(`upstream::client`) follows no redirects, ignores `HTTP(S)_PROXY`, and asks for no
compression, so the response bytes pass through as sent.

**Back to the client:** upstream status, `Content-Type` and body. Upstream
`x-ratelimit-*` and `Set-Cookie` are dropped. The proxy adds the CORS headers, and
its own rate-limit headers (D9): `x-ratelimit-remaining` and `x-ratelimit-reset` on
every response to an authenticated client (`forward` sets them when it took a token,
`auth` otherwise, from the bucket as it stands), and `retry-after` on its 429.

## 4. Configuration

Schema as in the PRD; valet accepts the subset in `docs/plans/m0.md` ("Configuration")
plus `[upstream] referer` and `title` (M1), the client keys `origins`, `models`,
`extras`, `requests_per_minute` and the `[log]` table (M2), and any unknown key is an
error. These rules are enforced at load time
(`src/config.rs`; startup fails otherwise, naming the file and the key):

- Exactly one of `key_env` or `key_file` (D13). A `key_file` must not be readable by
  group or others (`0600` or `0400`); the key must be visible ASCII.
- Exactly one `[[listen]]` until M4, with non-empty `hosts`, and not on `0.0.0.0` or `::`.
  *(planned, M4)* more listeners, and `allow_any_interface = true` to allow those addresses.
- *(planned, M4)* A Unix socket listener has no `hosts` key; any other listener must have one (D10).
- Every origin a `[[client]]` lists is also in `[cors].origins` (D7), and passes the same
  exact-origin rule. Default `origins = []`: local programs only (D34).
- Origins are exact serialized origins (`scheme://host[:port]`): no `*`, no `null`, no
  path or trailing slash, no default port, lower case (S11). `allow_headers` and
  `expose_headers` are header names without `*`.
- At least one `[[client]]`; unique names; `token_sha256` is 64 hex characters.
- Each client has a non-empty `models` (D34): patterns of printable ASCII without spaces
  or `:`, where `*` matches any run of characters (D27).
- `extras` entries are `web_search`, `nitro`, `plugin:<id>` or `tool:<type>` (D28);
  `plugin:web`, the web-search tool types and `tool:function` are refused with a hint.
- `requests_per_minute` is 1 to 100 000, default 60 (D30). `[log] format` is `text`
  (default) or `json` (D31).
- Origins, models, extras and rate are in effect (F15, step 6; D1, step 7; D30, step
  8). `[log] format` picks the subscriber in `main`, after the config
  loads (errors before that go to stderr as plain text). `models` and `extras`
  also filter `/v1/models` (D32).
- On SIGHUP (D36, § 2a) the file and the key are loaded and checked by these same
  rules. `[[client]]`, `[cors]` and `[upstream]` (key included) apply to new requests;
  `[[listen]]` and `[log]` keep their running values and a change to them is logged as
  needing a restart; a file or key that fails to load changes nothing. With `key_env`
  a reload re-reads the process environment, so the key stays the same; `key_file`
  rotates it.
- `hosts` may name `host.docker.internal:<port>` for Docker Desktop containers (D38);
  it is never a default.

## 4a. The key

`UpstreamKey` (`src/key.rs`) wraps a `SecretString`: no `Debug` or `Display` (checked at
compile time), zeroed on drop. Buffers that held the key while loading are zeroized; the
only way out is `bearer()`, a header value marked sensitive. Copies outside valet's
control remain: the process environment (`key_env`) and the bytes handed to `reqwest`.
`tests/no_key_leak.rs` checks a response from every refusal and every endpoint (502, 504
and an idle cut included; from M2 the client-origin, model and extra 403s, the proxy's
429, a filtered `/v1/models` and its 502 `upstream_invalid_response`; from M3 a call
through `Host: host.docker.internal:<port>`, a reload to another key and reloads that
fail on the key or the config) and every `trace`-level log line for it, written in both
log formats. The config can hold a key by mistake, and error messages quote config
text: those messages pass through `key::redact_keys`, and a `key_env` or `key_file`
that is itself a key is refused without being repeated (D39).

## 5. Decisions

| # | Decision | Choice (date, agreed by) | Rejected alternatives |
|---|---|---|---|
| D1 | What the model allowlist checks | `model` and every entry of `models` must match the client's allowlist. Paid extras are refused unless the client's config allows them: `plugins`, model suffixes such as `:online`, and paid built-in tools in `/v1/responses` (e.g. web search). Unknown cost-bearing fields are refused (fail closed). (2026-12-03, Karl; "unknown cost-bearing fields" made concrete in D33, 2026-12-04) | Check only `model` (bypassable through `models`); check `model` + `models` but let extras through; refuse `models` outright (breaks fallback routing) |
| D2 | Spend control | No local budget in v1. OpenRouter's per-key credit limit is the spend backstop; locally only rate limits. Responses pass through untouched, with no SSE parsing. (2026-12-03, Karl) | Daily budget in USD from `usage.cost`; daily budget in tokens (cost varies too much by model) |
| D3 | Spend backstop | The OpenRouter key used by valet should have a credit limit set in OpenRouter's dashboard; the setup documentation says so. This settles the PRD's "per-key limits as a backstop" question. (2026-12-03, Karl) | Local accounting only |
| D4 | Request bodies | Always read in full up to the S6 size cap, parsed and checked, then forwarded. Only responses are streamed. (2026-12-03, Karl) | Streaming the body when no allowlist is set (two code paths) |
| D5 | Attribution headers | Client `HTTP-Referer` / `X-Title` are always dropped; set from `[upstream] referer` / `title` when configured. (2026-12-03, Karl) | Client value wins; per-client values |
| D6 | Status of a refused preflight | 403 with no CORS headers, whatever the reason (origin, path or method). 404 is for non-`OPTIONS` requests to unknown paths. (2026-12-03, Karl) | 404 for preflights on unknown paths |
| D7 | Global vs per-client origins | Config load fails if a client lists an origin missing from `[cors].origins`. (2026-12-03, Karl) | — |
| D8 | Default `[cors].allow_headers` | `authorization`, `content-type`, plus the `x-stainless-*` headers the OpenAI JS SDK sends on chat and Responses calls, listed by exact name (no wildcard). The list is taken from the current `openai` npm package, not from waos: waos programs call through `/bin/fetch` / `net_http_open` and send none of them (spike S1). From `openai` 7.69.0: `x-stainless-arch`, `-helper-method`, `-lang`, `-os`, `-package-version`, `-retry-count`, `-runtime`, `-runtime-version`, `-timeout`; the polling headers (`-poll-helper`, `-custom-poll-interval`) are left out, because they only go to endpoints valet does not serve. They are never forwarded (§3). (2026-12-03, Karl; list reworded 2026-12-03, Karl) | Minimal default plus documentation (first browser test fails silently) |
| D9 | Rate-limit headers | The proxy's per-client limiter sets `x-ratelimit-remaining` and `x-ratelimit-reset` on every response and `retry-after` on its 429. Upstream `x-ratelimit-*` are dropped. (2026-12-03, Karl) | Only `retry-after`; passing upstream's through |
| D10 | `Host` check on Unix sockets | No `Host` check on Unix socket listeners; their config has no `hosts`. DNS rebinding cannot reach a socket. (2026-12-03, Karl) | Requiring configured hosts on sockets |
| D11 | 421 response | The body names the expected address, e.g. "use 127.0.0.1:8080", since `localhost` is the common cause. (2026-12-03, Karl) | — |
| D12 | Milestone order | A spike on Chrome's Loopback Network prompt from a waos dedicated worker comes first, then a browser-first M0 (one streamed chat call from waos). The PRD's M1–M4 become M1–M3 around it (see `PLAN.md`). (2026-12-03, Karl; confirmed by spike S1 the same day: `spikes/s1-worker-loopback.md`) | Spike, then the PRD's order; PRD's order with the worker question as an M2 hand check |
| D13 | Key source | Exactly one of `key_env` / `key_file` in config, with no fallback chain. `key_file` must be `0600` or startup fails (S10). macOS Keychain (`keychain = …`) comes in a later milestone. (2026-12-03, Karl; Keychain moved out of M3, 2026-12-05, Karl) | Keychain as default from the start; env var only |
| D14 | APIs in v1 | `/v1/chat/completions`, `/v1/models` and `/v1/responses`. `/v1/embeddings` and `/v1/messages` stay *Could*, as later standalone tasks. (2026-12-03, Karl) | Chat completions only; adding `/v1/messages` |
| D15 | Body logging | No prompt or completion bodies are logged in v1, under any flag. (2026-12-03, Karl) | A per-client `log_bodies` flag |
| D16 | Client transport on the same machine | TCP on `127.0.0.1`, no TLS. Browser tabs use the loopback listener; VMs and LAN sandboxes use explicitly configured listeners. (PRD v2, 2026-12-03, Karl) | TLS on loopback; LAN listener for browsers (blocked by `Permissions-Policy: local-network=()` on waos) |
| D17 | Names | Crate `valet-proxy`, binary `valet`, config `~/.config/valet/valet.toml`. (PRD v2, 2026-12-03, Karl) | `valet` as crate name (taken on crates.io) |
| D18 | Core crates | `tokio`, `axum`, `reqwest` (rustls), `tower-http`, `serde`/`toml`, `secrecy`, `subtle`/`sha2`, `tracing`. CORS is a small hand-written layer, not `tower-http`'s `CorsLayer`. (PRD v2, 2026-12-03, Karl) | Raw `hyper` (more hand-written routing); `CorsLayer` (splits S11, F15 and refusal logging across places) |
| D19 | Wire format for agents | OpenAI formats, passed through transparently; no translation between providers. (PRD v2, 2026-12-03, Karl) | Translating to/from Anthropic format |
| D20 | Upstream in tests | A fake OpenRouter: an in-process `axum` server started by each test on an ephemeral `127.0.0.1` port, with `[upstream].base_url` pointing at it. Tests control its timing exactly (streaming, disconnects) and can assert on what it received. (2026-12-03, Karl) | `wiremock` (extra crate; awkward for timed streams and detecting disconnects) |
| D21 | Error body for proxy-side errors | OpenAI's format: `{"error": {"message": "...", "type": "...", "code": "..."}}`, with `type` from OpenAI's set (`invalid_request_error`, `authentication_error`, `permission_error`, …) and `code` a stable valet string (e.g. `invalid_api_key`, `origin_not_allowed`). Messages never contain key material (S4). Upstream error bodies pass through unchanged (F8). (2026-12-03, Karl) | A valet-specific format (SDKs would not parse it) |
| D22 | `/v1/models` in M1 | Forwarded to `<base_url>/models` with the client's query string, response passed through untouched; no filtering until M2 brings allowlists. (2026-12-03, Karl) | Filtering by a per-client list already in M1 |
| D23 | `valet token new <name>` | Prints the token once and a ready `[[client]]` block (name, `token_sha256`) to paste; never edits `valet.toml`. Token format `valet_` + 64 hex characters (32 bytes from the OS random source); the prefix makes a leaked token easy to recognise and search for. (2026-12-03, Karl) | Editing the config in place (a tool rewriting the security config; comments and layout at risk); plain hex without a prefix |
| D24 | Upstream timeouts | Connect 10 s (a failure is 502 `upstream_unreachable`); response headers within 600 s, else 504 `upstream_timeout`; while streaming, at most 120 s without any bytes (keep-alive comments count), else the stream is cut and the connection closed, logged at `warn`. No cap on total length. Constants until M4 makes limits configurable. (2026-12-03, Karl; "M3" became M4 when the milestone was split, 2026-12-05) | Connect + headers only (a stalled stream holds a connection forever); one overall limit (cuts long legitimate streams) |
| D25 | Checking the OpenAI Python SDK (M1 exit) | A check script run by hand in a throwaway venv drives valet with the real SDK against the fake upstream (chat streamed and not, Responses); the exit demo repeats it with the real key. Not part of `cargo test`. (2026-12-03, Karl) | Only the exit demo |
| D26 | A refused request's unread body | Before answering, valet reads and drops up to 64 KiB of a body that nothing read, for at most 1 s, so the refusal is not lost to a TCP reset. A body declared larger is not drained; that connection may still end in a reset. Found as flaky tests (#15), reproduced by sending the body after the response. (2026-12-04, Karl: the fix recommended on #15) | Fixing only the test harness (real clients would still lose the 401); draining up to the 4 MiB body cap (more work for an unauthenticated request) |
| D27 | Model patterns (F13) | A `[[client]] models` entry is an exact model id in which `*` matches any run of characters, `/` included (`anthropic/*`, `openai/gpt-*`, `*`). It is matched against the requested id with its `:suffix` part removed; suffixes follow D28. Patterns contain no `:`. (2026-12-04, Karl) | Matching the full id with suffix (`anthropic/*` would allow `:online`); regular expressions |
| D28 | Allowing paid extras (D1) | One list per client, `extras`, empty by default. `web_search` allows web search in all four forms (the `:online` suffix, the `web` plugin, `web_search_options`, a web-search tool); `nitro` the priority-priced `:nitro` suffix; `plugin:<id>` one plugin; `tool:<type>` one non-function tool type. Always allowed: the suffixes `:free`, `:floor` and `:exacto`, `function` tools, and a plugin entry with `"enabled": false`. Any other suffix, plugin or tool type is refused with 403 (fail closed). Found in OpenRouter's docs, 2026-12-04. (2026-12-04, Karl) | Separate flags (`allow_plugins`, `allow_online`, …) |
| D29 | Paid built-in tools (chat and Responses) | Every `tools[].type` other than `function` counts as a paid built-in and needs `tool:<type>` in `extras` (web-search types need `web_search`). This covers OpenAI-native types (`web_search_preview`, `code_interpreter`, …) and OpenRouter's `openrouter:*` server tools, including ones added later. (2026-12-04, Karl) | A list of known paid types (misses new ones) |
| D30 | Rate limit (F14, D9) | In-memory token bucket per client: capacity `requests_per_minute` (default 60), refilled continuously. A request takes a token only after passing every other check (step 8). `x-ratelimit-remaining` = whole tokens left; `x-ratelimit-reset` = seconds until the bucket is full; `retry-after` on a 429 = seconds until the next token. (2026-12-04, Karl) | Fixed one-minute windows (bursts of twice the limit at the boundary) |
| D31 | Log format | `[log] format = "text" \| "json"`, default `text`; the same fields in both (method, path, origin, client, model, status, latency). The model comes from the parsed request body; no token counts, since that would mean parsing the response (D2). (2026-12-04, Karl) | JSON only; switching on whether stderr is a terminal |
| D32 | Filtering `/v1/models` (exception to untouched responses) | For `/v1/models` only, a 200 response is read whole (up to 16 MiB, with D24's limits), its `data` reduced to the models the client may call (D27, D28), and sent as JSON. Other statuses pass through untouched. Chat and Responses stay untouched and streamed. (2026-12-04, Karl) | Passing the full list through (agents would choose models they then get 403 for) |
| D33 | What "unknown cost-bearing fields" in D1 means | valet fails closed at the known places where cost is added: model suffixes, `plugins`, `tools[].type`, `web_search_options`, `models`. Unknown top-level fields pass through. The credit limit on the key (D3) catches the rest. The README says that plugins enabled in OpenRouter's account settings bypass valet and should stay off. (2026-12-04, Karl) | An allowlist of top-level fields per endpoint (breaks with every SDK update) |
| D34 | Client defaults | `models` is required: a config without it fails to load, with a hint to write `models = ["*"]`. `origins` defaults to `[]` (local programs only). A request with no `model` is refused with 403, since OpenRouter would use the account's default model. (2026-12-04, Karl) | `models` defaulting to everything; `origins` defaulting to `[cors].origins` |
| D35 | License | The crate is MIT licensed (`license = "MIT"`, a `LICENSE` file at the root), so it can be published to crates.io (M3). (2026-12-05, Karl) | `MIT OR Apache-2.0` (the Rust default) |
| D36 | SIGHUP reload (F18) | On SIGHUP valet re-reads the config and the key. Clients, `[cors]` and `[upstream]` (key included) take effect for new requests; a removed client's token gets 401 at once, and its streams already open run to the end. `[[listen]]` and `[log]` are not reloaded: a change to them is logged at `warn` as needing a restart. A config or key that fails to load or validate leaves the running one in place, logged at `error`. Rate-limit buckets carry over by client name, capped at the new rate. (2026-12-05, Karl) | Cutting a removed client's open streams; refusing to keep running on a bad reload; reloading listeners too |
| D37 | Service units | A launchd plist and a systemd unit ship as files in the repo, with README steps to install them; no `valet service install` command. (2026-12-05, Karl) | An installer subcommand that writes into `~/Library/LaunchAgents` or the systemd directories |
| D38 | Docker Desktop | Containers reach valet's loopback listener through `host.docker.internal` (spike S3). The name is not a default `hosts` entry: the README shows how to add `host.docker.internal:<port>`. (2026-12-05, Karl) | Accepting `host.docker.internal` by default; a separate listener for containers |
| D39 | A key pasted into the config (#31) | Error messages that repeat config text never show a key-like token: one starting `sk-`, at least 24 characters of letters, digits, `-` and `_`. `key_env` or `key_file` set to such a value is refused with "looks like the key itself" and what belongs there; anywhere else (a TOML parse snippet, a value quoted by validation, a name or path) the token is replaced by `<looks like a key; not shown>` (`key::redact_keys`). Applies at startup and on reload, which writes these errors to the log. (2026-12-05, Karl) | Dropping the source snippet from every TOML error; leaving it as a user error outside S1 |
| D40 | Versioning and releases | Semantic versioning. The version is written only in `Cargo.toml`; the binary reads it (`valet --version`, `CARGO_PKG_VERSION`) and the README names no version. `CHANGELOG.md` (Keep a Changelog) is written by hand under "Unreleased" in the same change as the code. A release is `cargo release <level or version>` (`release.toml`): it bumps `Cargo.toml` and `Cargo.lock`, turns "Unreleased" into the version and date, commits and tags `vX.Y.Z` (no pre-releases). It is run through `scripts/release.sh <level or version>`, which first runs the gates and refuses an empty "Unreleased"; nothing leaves the machine unless Karl passes `--publish`, which pushes `main` and the tag, runs `cargo publish` and creates the GitHub release from the changelog section. The semver promise covers the command line, the config format, the HTTP behaviour (endpoints, status and error codes) and the JSON log fields, not the Rust library API. Before 1.0 a breaking change or a feature bumps the minor version, a fix the patch. The first release is 0.2.0. (2026-12-05, Karl; `scripts/release.sh` and `--publish` added 2026-12-19, #35) | Tagging the current 0.1.0 commit as v0.2.0; a release script with `cargo set-version`; a changelog generated from commits; the library API under semver |
