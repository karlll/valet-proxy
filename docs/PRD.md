# PRD: valet-proxy, a local LLM key-swapping proxy (Rust)

Dec 3, 2026 · @Karl · v3: review decisions D1–D15 folded in (see [`architecture.md`](architecture.md) § 5); milestones moved to [`PLAN.md`](PLAN.md)

*v4 (2026-12-27): git as a second service beside inference (D41–D52 in [`architecture.md`](architecture.md) § 5). Built in M5 (2026-12-28); git tokens held by valet (F28, S17) in M6 (2026-12-29).*

*v2: loopback by default, browser clients (CORS), local clients; named valet-proxy.*

## Summary

**Name.** The crate is `valet-proxy` (the name `valet` is taken on crates.io); the binary it installs is `valet`. Like a valet key, the token an agent gets does one limited job and can be taken back, while the owner keeps the real key.

A single-binary Rust proxy lets agents call OpenRouter through an OpenAI-compatible API without ever holding the OpenRouter key. It listens on the loopback address by default, and can also listen on a LAN, VM-bridge or Unix-socket address that is named explicitly.

It serves three kinds of client with the same tokens and the same rules:

- **Programs on the same machine**: scripts, CLIs, editors, agent harnesses run by the user.
- **Agents in a browser-based environment on the same machine**, such as waos (an operating system in a browser tab). Their requests are made by the browser, so the proxy must answer CORS.
- **Sandboxes elsewhere**: a VM, a container, or another machine on the LAN, on an explicitly configured listener.

Each client gets only a low-value, revocable proxy token. The proxy swaps it for the real key on every outgoing request.

**Git** (v4). The same agents need git, and an agent in a browser tab cannot reach GitHub or the other public hosts: they send no CORS headers, so the browser withholds their answers. valet therefore gets a second service, a git relay. It passes git's own HTTP requests to a list of hosts and adds the CORS headers. One valet serves inference, git or both, as its config says (D41).

## Goals and non-goals

The proxy has one job: let agents use services that need the owner's credentials or the owner's network position, within limits the owner sets. In v1 the only service is OpenRouter; v4 adds git. Everything else is deliberately out of scope.

**Goals**

- Clients never see the OpenRouter key, in config, environment, logs or error messages.
- Existing OpenAI SDKs and agent harnesses work by changing only the base URL and API key.
- Works for programs on the same machine and for agents running in a browser tab on it, with no TLS and no extra setup beyond a token and, for browsers, an allowed origin.
- Can also serve sandboxes on a VM bridge or the LAN, when such a listener is configured.
- Small enough to audit end to end: one binary, one config file, no database.
- Streaming responses behave the same as direct OpenRouter calls.
- git in waos clones from and pushes to the public hosts with git itself unchanged, and each client reaches only the repositories it was given.
- Either service works without the other: git needs no OpenRouter key.

**Non-goals (v1)**

- Multi-provider routing, fallbacks or format translation between providers.
- Prompt caching, semantic caching, guardrails or content filtering.
- A web UI, user accounts or billing.
- Exposure to the public internet.
- Local spend accounting or budgets: OpenRouter's per-key credit limit is the backstop (D2, D3).
- Logging prompt or completion bodies, under any flag (D15).
- A general web proxy or CORS relay: only git's requests, only to listed hosts (D43, D45).
- `ssh://` and `git://`, git LFS, and the hosts' REST APIs.
- Rules about branches or the content of a push. valet does not parse packs; branch protection belongs to the host.

## Clients and transports

| Client | Reaches the proxy over | Sends `Origin` | Needs CORS | Example |
| --- | --- | --- | --- | --- |
| Local program | `http://127.0.0.1:8080` | No | No | OpenAI Python SDK with `base_url="http://127.0.0.1:8080/v1"` |
| Agent in a browser tab | `http://127.0.0.1:8080`, through the browser's `fetch` | Yes: the page's origin | **Yes** | An agent in waos, page `https://waos.computer` |
| VM or container on this machine | A bridge address, or a mounted Unix socket | No | No | A VM on `192.168.64.1:8080` |
| Machine on the LAN | An interface address, optionally with TLS | No | No | A sandbox host on the home network |

Use the loopback **address** `127.0.0.1`, not the name `localhost`. The name can resolve to `::1` first, where an IPv4-only listener refuses the connection. A browser also treats `http://localhost:…` and `http://127.0.0.1:…` as different origins.

**Browser specifics** (Chrome, current versions):

- `http://127.0.0.1` counts as a secure context. A page on `https://` may call it without a mixed-content block, so loopback needs no TLS.
- A public page that calls a loopback address triggers Chrome's **"Loopback network"** permission prompt (Local Network Access) the first time. A page on a loopback origin itself, such as a dev server on `http://localhost:5173`, gets no prompt.
- A page that calls a LAN address needs the separate "Local network" permission, which a site may block for all its scripts. waos.computer does (`Permissions-Policy: local-network=()`). **Browser clients therefore use the loopback listener.**

## Deployment context and threat model

The proxy runs on a trusted host; the clients are the untrusted side. An agent is assumed to be steerable by hostile input, such as a prompt-injected web page or file.

| Threat | Mitigation |
| --- | --- |
| Agent reads or exfiltrates the OpenRouter key | The key exists only in the proxy process; the agent holds a proxy token that is useless elsewhere |
| Agent runs up spend with its proxy token | Per-token model allowlist (covering `models` and paid extras) and rate limit; tokens are revocable; a credit limit on the OpenRouter key caps total spend |
| Agent steers the proxy to another host (SSRF) | Inference: the upstream host is fixed in config; clients cannot supply URLs or host headers. Git: the client names the host, so it must be on the configured list, over `https:`, and resolve to a public address, checked on the address connected to (S13) |
| Agent sends private code out, or damages a repository | Reading and pushing are separate rights per client, by repository (F22). An agent that may read private code and push anywhere can still leak it, so push rights should name single repositories |
| A git login reaches the wrong host | Redirects to another host are refused (S14). git sees every host behind valet as one, `127.0.0.1:8080`, so by default it sends one host's stored login to another. With tokens held by valet (F28) git stores no login, and valet sends each token only to its own host's repositories (D54). Outside a sandbox, the documented setup gives each host its own credential helper (D52); valet cannot enforce that |
| Agent reads the git host's token | Tokens held by valet (F28) never reach the client, and a client named in a credential never sends a login of its own (D55). A client whose git sends its own login holds the token, and valet's limits can be bypassed with it, so that is for git outside a sandbox only |
| Other devices on the LAN use the proxy | Default listener is loopback only; any other listener is named explicitly; a token is required on every request |
| Token sniffed on the LAN | Loopback never leaves the machine; LAN listeners can use TLS; VMs can use a bridge or a Unix socket |
| **Another web page in the user's browser calls the proxy** | It has no token. Requests with an `Origin` not on the list are refused with 403, and preflights from it get no CORS approval, so the browser never shows it a response |
| **DNS rebinding** (a hostile name resolved to 127.0.0.1) | The `Host` header must be one of the listener's configured names (`127.0.0.1:8080` by default); anything else gets 421. Unix sockets are out of a browser's reach and skip the check |
| **Every program in a browser environment can use its token** | Accepted: an origin like waos runs many programs under one origin, and the browser cannot tell them apart. Give such a client its own token, with a tight allowlist and rate limit |
| Key leaks through logs or errors | The key is held as a secret type, headers are redacted, upstream auth is never echoed back |

**Out of scope:** a compromised host, and a malicious user with root on the proxy machine.

**Programs run by the same user** are outside what the proxy can protect. Such a program could read the key's source itself: the environment variable, the file, or (after a prompt) the Keychain. For them the proxy is a convenience and a control point (one place for limits and logs), not a secret boundary. The boundary holds for sandboxes and browser tabs, which cannot read the host's files.

## Functional requirements

The proxy accepts OpenAI-style requests with a proxy token, replaces the token with the OpenRouter key, and streams the upstream response back unchanged.

| ID | Requirement | Priority |
| --- | --- | --- |
| F1 | Listen on `127.0.0.1:8080` by default. Further listeners (an interface address, a VM bridge, a Unix socket) are configured explicitly. `0.0.0.0` or `::` requires `allow_any_interface = true` | Must |
| F2 | Serve `POST /v1/chat/completions`, both streaming (SSE) and non-streaming | Must |
| F3 | Serve `GET /v1/models`, optionally filtered by the allowlist | Must |
| F4 | Authenticate each request by `Authorization: Bearer <proxy token>` against tokens in config; an unknown token returns 401 in OpenAI error format | Must |
| F5 | On the outgoing request, drop the client `Authorization` header and set `Authorization: Bearer <OpenRouter key>` | Must |
| F6 | Forward to a fixed upstream base URL, `https://openrouter.ai/api/v1` by default; clients cannot change host, scheme or port | Must |
| F7 | Stream SSE chunks to the client as they arrive, with no buffering of the full response, and cancel the upstream call when the client disconnects | Must |
| F8 | Pass upstream status codes and error bodies through; map proxy-side failures to 502 or 504 in OpenAI error format | Must |
| F9 | Build outgoing headers from an allowlist (`Authorization`, `Content-Type`, attribution from config); never copy client headers. In particular `Cookie`, `Origin`, `Referer`, `HTTP-Referer`, `X-Title`, `X-Api-Key`, `x-stainless-*` and hop-by-hop headers are dropped | Must |
| F10 | **CORS for browser clients**: answer preflights and add CORS headers for the origins in config, as specified in "Browser clients and CORS" below | Must |
| F11 | **`Host` check**: accept only the `Host` values configured for the listener; others get 421, with a body naming the expected address (D11). Unix socket listeners have no `Host` check (D10) | Must |
| F12 | Optionally set OpenRouter attribution headers (`HTTP-Referer`, `X-Title`) from config; the client's values are always dropped (D5) | Should |
| F13 | Per-token model allowlist, enforced on the parsed request body: `model` and every entry of `models` must match. Paid extras (`plugins`, suffixes such as `:online`, paid built-in tools in `/v1/responses`) are refused unless the client allows them (D1) | Should |
| F14 | Per-token rate limit (requests per minute). Every response carries `x-ratelimit-remaining` and `x-ratelimit-reset` from the proxy's limiter, and a 429 carries `retry-after`; upstream rate-limit headers are dropped (D9) | Should |
| F15 | Per-token allowed origins: a token meant for a browser client is accepted only with its origin, and a token for a local program only without one. A client's origins must all appear in `[cors].origins`, or the config fails to load (D7) | Should |
| F16 | Serve `POST /v1/responses` (OpenAI Responses API), streamed and not (D14) | Must |
| F17 | Anthropic-style `/v1/messages` passthrough for agents that speak that API | Could |
| F18 | Reload tokens, origins and the key on SIGHUP without a restart | Could |
| F19 | Serve `POST /v1/embeddings` | Could |

**Git relay** (v4). F6 and F9 above apply to inference only; git has its own rules here. F20–F27 are built in M5, F28 in M6 (D42).

| ID | Requirement | Priority |
| --- | --- | --- |
| F20 | Inference and git are each on only if configured (`[upstream]`, `[git]`); at least one must be. The paths of a service that is off return 404 (D41) | Must |
| F21 | Relay git's smart HTTP requests under `/git/<host>/<repository path>`: `GET …/info/refs?service=git-upload-pack` or `git-receive-pack`, `POST …/git-upload-pack` and `POST …/git-receive-pack`. Nothing else (D43) | Must |
| F22 | Per-client rights by repository: `git_read` and `git_push`, both empty by default. Push includes read (D44) | Must |
| F23 | Authenticate git requests by the header `X-Valet-Token`, which is never forwarded. `Authorization` belongs to the git host and is passed on to it, except from a client named in a held token's `clients` (D46, D55) | Must |
| F24 | Stream both directions without holding a pack in memory; end the upstream request when the client goes away (D47) | Must |
| F25 | Refusals are `text/plain`, which git shows to its user, and say which rule refused: token, host, repository or right. valet itself never answers 401 on git paths, because git would then ask for a login (D48) | Must |
| F26 | Rate-limit git separately from inference, with its own allowance per client (D49) | Must |
| F27 | `valet init` writes a first config for inference, git or both, never over an existing file, and prints each token once with the settings to paste into the client (D50) | Should |
| F28 | Hold git hosts' tokens in valet and add them to matching requests, so that clients never have them (D51) | Should |

**Token exchange.** Proxy tokens are random strings of at least 32 bytes, generated by `valet token new <name>`, which prints the token once and stored in config as hashes. The OpenRouter key is read from exactly one source named in config: `key_env` (an environment variable) or `key_file` (a file that must have mode `0600`), with no fallback chain; the macOS Keychain (`keychain`) follows in a later milestone (D13).

## Browser clients and CORS

A request from code in a web page goes through the browser, and the browser enforces the **same-origin policy**. The page `https://waos.computer` and the proxy `http://127.0.0.1:8080` are different origins. So the browser lets the page's code read a response only if the proxy's response says that this origin may read it. That agreement is CORS (Cross-Origin Resource Sharing).

**CORS is not access control against non-browser clients.** `curl` or a script can send any `Origin`, or none, and reads every response. The token is what protects the proxy. CORS only decides which **web pages** the browser lets read the proxy's responses.

### What the browser sends

A chat call from a browser carries `Authorization` and `Content-Type: application/json`. Neither is allowed on a "simple" cross-origin request, so the browser first sends a **preflight**:

```http
OPTIONS /v1/chat/completions HTTP/1.1
Host: 127.0.0.1:8080
Origin: https://waos.computer
Access-Control-Request-Method: POST
Access-Control-Request-Headers: authorization, content-type
```

The preflight carries **no `Authorization` header and no body**. The browser asks permission before it sends anything secret. Only if the answer allows the method, the headers and the origin does it send the real request, which also carries `Origin`.

### What the proxy must answer

**To a preflight from an allowed origin**, on an allowed path:

```http
HTTP/1.1 204 No Content
Access-Control-Allow-Origin: https://waos.computer
Access-Control-Allow-Methods: GET, POST
Access-Control-Allow-Headers: authorization, content-type
Access-Control-Max-Age: 600
Vary: Origin
```

- **`Access-Control-Allow-Origin`** echoes the request's origin exactly, and only if it is in the config. Never `*`, and never `null` (the origin of `file:` pages and sandboxed iframes).
- **`Access-Control-Allow-Headers`** lists what the client may send. If a harness adds headers, they must be listed, or the preflight fails and the call looks like a dead network. The default list includes the `x-stainless-*` headers the OpenAI JS SDK sends, by exact name (D8). The list is configurable; the proxy never echoes whatever was asked for. Allowing a header here does not mean it is forwarded (F9).
- **`Access-Control-Max-Age`** lets the browser cache the answer, so later calls skip the preflight. Chrome caps it at 7200 s; 600 s is a reasonable default that still lets a config change take effect.
- **`Vary: Origin`**, because the answer depends on the origin.
- If the preflight also carries `Access-Control-Request-Private-Network: true` (from Chrome's older Private Network Access scheme), add `Access-Control-Allow-Private-Network: true`. Current Chrome uses a permission prompt instead, but answering costs nothing and helps older versions.

**To a preflight from any other origin, or for another path or method:** 403 with no CORS headers, whatever the reason (D6). The browser then refuses to send the real request.

**On every real response to an allowed origin**, including 401, 403, 404, 429, 502 and 504, and including every streamed response:

```http
Access-Control-Allow-Origin: https://waos.computer
Vary: Origin
Access-Control-Expose-Headers: retry-after, x-ratelimit-remaining, x-ratelimit-reset
```

- **The CORS headers must be on error responses too.** Without them, the browser hides the status and the body from the page. The agent sees only a network error: in waos `ECONNREFUSED`, in browser JavaScript `TypeError: Failed to fetch`. An expired token would then look the same as a stopped proxy.
- **`Access-Control-Expose-Headers`**: a page can read only a few response headers by default (`content-type` among them). Expose the ones an agent needs, such as `retry-after` for rate limits.
- **No `Access-Control-Allow-Credentials`.** The proxy token travels in `Authorization` set by the page's code. That is not a "credential" in CORS terms (cookies, HTTP authentication, client certificates), so the browser needs no permission to send it.

**Real requests with an `Origin` that is not allowed** get 403 before any token check or upstream call. **Requests without `Origin`** are local programs or sandboxes: no CORS headers, the token decides.

### Consequences for the design

1. **There is one unauthenticated route.** A preflight cannot carry the token, so `OPTIONS` on the allowed paths must be answered without one. It must stay trivial: no upstream call, no token lookup, no body, the same answer for everyone from a given origin. It reveals only that the proxy exists and which methods and headers it takes.
2. **The proxy must know about origins.** The config gains a list of allowed origins, compared as exact strings (`scheme://host:port`). `http://localhost:5173` and `http://127.0.0.1:5173` are two entries.
3. **Mistakes fail silently on the client side.** A missing origin, a header not in the list, or a missing CORS header on an error response all look like a dead network to the agent. So the proxy logs every refused preflight and every refused origin, with the origin and the requested method and headers, at `info` level. That log is the only place the cause is visible.
4. **An allowed origin is allowed as a whole.** The browser cannot tell the programs of one origin apart. In waos every program runs under `https://waos.computer`, so any program there that finds the token can use it. Give each browser environment its own token, with its own allowlist and rate limit (F13–F15).
5. **The extra round trip is negligible.** A preflight on loopback takes well under a millisecond, and `Max-Age` removes most of them.
6. **CORS does not affect streaming.** Once allowed, an SSE response reaches the page chunk by chunk, and an aborted `fetch` closes the connection, which F7 already handles.
7. **Two checks only matter because of browsers:** the `Origin` refusal (other web pages) and the `Host` check (DNS rebinding, F11). Non-browser clients never trip either when they use the configured address.

## Security requirements

The key must not be recoverable from anything a client can see: responses, errors, timing or logs.

- **S1.** Hold the upstream key in a secret wrapper type that has no `Debug` or `Display` output, and zero it on drop.
- **S2.** Compare proxy tokens in constant time, and store only their hashes in config.
- **S3.** Never copy upstream request headers into logs, and redact `Authorization` everywhere.
- **S4.** Never reflect the upstream `Authorization` header or any key material in a response or error body.
- **S5.** Allow only fixed paths (`/v1/chat/completions`, `/v1/responses`, `/v1/models`, plus any enabled optional ones), with `OPTIONS` on them for preflights. Other non-`OPTIONS` requests return 404; a refused preflight returns 403 (D6). With `[git]`, also the paths of F21, matched by shape. A preflight on such a path gets the same answer whether or not the host and repository are allowed, since it carries no token.
- **S6.** Cap request body size and request duration; reject `Transfer-Encoding` tricks and oversized headers. The body cap also bounds the proxy's own buffering: request bodies are read in full before they are checked and forwarded (D4). Git bodies are streamed and not capped; the idle limit applies to them (D47).
- **S7.** Default to the loopback listener. Refuse to start on `0.0.0.0` or `::` without an explicit `allow_any_interface = true`.
- **S8.** Support TLS via rustls, or a Unix socket listener, for listeners that are not loopback.
- **S9.** Do not log prompt or completion bodies by default; log only token name, origin, model, status, latency and token counts.
- **S10.** Fail closed: if the key is missing or unreadable at startup, exit with an error instead of forwarding unauthenticated.
- **S11.** Allowed origins are exact strings. Never `*`, never `null`, no wildcards or suffix matches.
- **S12.** Order the checks for every request: `Host`, then `Origin`, then path and method, then token, then allowlist and limits, and only then the upstream call. The full order is in `architecture.md` § 2.
- **S13.** Git connects only to hosts on the configured list, by `https:`, and only to public addresses. The check is on the address being connected to, so that a DNS answer cannot change between check and use. Loopback, private, link-local, shared (`100.64.0.0/10`) and unspecified addresses are refused, for IPv6 and IPv4-mapped IPv6 too.
- **S14.** A redirect from a git host is handed back to the client as a valet URL only if it stays on the same host, and the new request passes every check again. A redirect to another host is refused: the browser sees one origin, valet, and would send the login along.
- **S15.** The git code never has access to the OpenRouter key: it has its own forwarder and HTTP client. The key-leak test covers every git path.
- **S16.** Never log or store `X-Valet-Token` or a git login; never log the query or body of a git request.
- **S17.** Git tokens held by valet (F28) follow S1, S4 and S10 like the OpenRouter key.

## Non-functional requirements and configuration

The proxy should add no noticeable delay to a call that already takes seconds. These are proposed targets, to be confirmed with measurements.

| Area | Target |
| --- | --- |
| Added latency | Under 5 ms at p99, excluding upstream time |
| First-byte streaming | First SSE chunk forwarded as soon as it arrives |
| Memory | Under 30 MB resident when idle |
| Packaging | One static-ish binary, `valet`, from the crate `valet-proxy` (`cargo install valet-proxy`); no runtime dependencies; runnable under launchd or systemd |
| Concurrency | At least 100 concurrent streams on a laptop-class machine |
| Observability | Structured logs via `tracing`; optional `/healthz` and a metrics endpoint on a separate port |

Configuration is a single TOML file, `~/.config/valet/valet.toml` by default (`valet --config <path>` to choose another); secrets are referenced, not inlined.

```toml
[[listen]]
address = "127.0.0.1:8080"              # the default; serves local programs and browser tabs
hosts = ["127.0.0.1:8080"]              # accepted Host values (F11)

# [[listen]]                            # optional: a VM bridge, with TLS
# address = "192.168.64.1:8443"
# hosts = ["192.168.64.1:8443"]
# tls = { cert = "...", key = "..." }

[upstream]
base_url = "https://openrouter.ai/api/v1"
key_env = "OPENROUTER_API_KEY"          # or key_file = "..." (mode 0600); exactly one
referer = "https://example.local"
title = "valet"

[cors]
origins = ["https://waos.computer", "http://localhost:5173"]
allow_headers = ["authorization", "content-type", "x-stainless-lang", "x-stainless-os"]  # …and the other x-stainless-* names, by exact name (D8)
expose_headers = ["retry-after", "x-ratelimit-remaining", "x-ratelimit-reset"]
max_age_seconds = 600

[[client]]
name = "cli"                            # local programs: no Origin allowed
token_sha256 = "<hash>"
origins = []
models = ["anthropic/*", "openai/gpt-*"]
requests_per_minute = 60

[[client]]
name = "waos"                           # agents in waos: only with this origin
token_sha256 = "<hash>"
origins = ["https://waos.computer", "http://localhost:5173"]
models = ["anthropic/claude-haiku-*"]
requests_per_minute = 20
```

With git, the same file also holds:

```toml
[git]                                   # leave out for inference only; leave out [upstream] for git only
hosts = ["github.com", "codeberg.org"]

[[client]]
name = "rig-waos-openrouter"            # rig's RIG_API_KEY: inference, no git
token_sha256 = "<hash>"
origins = ["https://waos.computer"]
models = ["deepseek/*"]

[[client]]
name = "rig-waos-git"                   # in git's own config: git, no inference
token_sha256 = "<hash>"
origins = ["https://waos.computer"]
git_read = ["github.com/*"]
git_push = ["github.com/karlll/scratch"]
git_requests_per_minute = 300
```

One client may have both kinds of rights. Two clients are the documented default: each token can be revoked and rotated alone, the log tells them apart, and the token in git's config cannot spend money. This does not separate them inside waos, where any program can read both.

In the client, git needs these settings, which `valet init` prints; the first is repeated for each host:

```sh
git config --global url.http://127.0.0.1:8080/git/github.com/.insteadOf https://github.com/
git config --global http.http://127.0.0.1:8080/.extraHeader "X-Valet-Token: valet_…"
```

A sandbox such as waos gets no login for the host: one stored there is readable by every program in it and works without valet. Private repositories and pushing from a sandbox wait for logins held by valet (F28). For git outside a sandbox, each host gets its own credential helper, and no general `credential.helper` may be set (D52):

```sh
git config --global credential.http://127.0.0.1:8080/git/github.com.helper "store --file=$HOME/.git-credentials-github.com"
```

## Architecture and Rust crates

A single async Rust service sits between the clients and OpenRouter, and reads the key from a local store.

```mermaid
flowchart LR
  subgraph Machine["The user's machine"]
    cli["Local program<br/>(no Origin)"]
    subgraph Browser["Browser tab, e.g. waos"]
      agent["Agent<br/>(Origin: https://waos.computer)"]
    end
    proxy["valet on 127.0.0.1:8080<br/>Host · Origin/CORS · token · limits"]
    store[("Key store<br/>env / file / Keychain")]
  end
  vm["VM or LAN sandbox<br/>(optional listener)"]
  or["OpenRouter<br/>https://openrouter.ai/api/v1"]
  cli -->|"Bearer proxy token"| proxy
  agent -->|"preflight, then Bearer proxy token"| proxy
  vm -.->|"Bearer proxy token"| proxy
  store --> proxy
  proxy -->|"Bearer OpenRouter key"| or
```

The request body is read in full, up to the size cap, and checked before it is forwarded (D4); chat request bodies are small. The upstream response is passed to the client as an untouched byte stream, so SSE chunks are forwarded as they arrive.

| Crate | Use |
| --- | --- |
| `tokio` | Async runtime |
| `axum` | HTTP server and routing on the listening side |
| `reqwest` (rustls) | Upstream client; `bytes_stream()` feeds the response body |
| `tower-http` | Body size limits, timeouts, request tracing. Its `CorsLayer` can do the CORS headers, but a small hand-written layer keeps S11, per-token origins (F15) and the refusal logging in one place |
| `serde`, `serde_json`, `toml` | Config, and reading `model` from request bodies |
| `secrecy` | Wrap the OpenRouter key so it cannot be printed |
| `subtle`, `sha2` | Constant-time token comparison against stored hashes |
| `tracing` | Structured, redacted logs |

Using `hyper` directly would trim dependencies, at the cost of more hand-written routing. `axum` is the pragmatic starting point.

## Milestones and acceptance criteria

The milestones, their scope and their exit criteria live in [`PLAN.md`](PLAN.md). Since v3 the order is browser-first (D12): a spike on loopback calls from a waos dedicated worker, then **M0**, one streamed chat call from waos through the proxy. M1 covers local programs and the full API surface (non-streaming chat, `/v1/models`, `/v1/responses`, error mapping), M2 the controls, and M3 hardening and packaging.

## Open questions

- How does Chrome's "Loopback network" prompt behave for requests made from a dedicated worker, where waos makes its network calls? Answered by spike S1 (`PLAN.md`), before M0.

*Settled in v2:* clients on the same machine, browser tabs included, reach the proxy over TCP on `127.0.0.1`, which needs no TLS. VMs and LAN sandboxes use an explicitly configured listener.

*Settled in v3* (details and rejected alternatives in `architecture.md` § 5):

- Key source: exactly one of `key_env` / `key_file` (0600), Keychain later (D13).
- Day-one APIs: OpenAI chat completions, models and Responses; `/v1/messages` and embeddings stay *Could* (D14).
- Spend: no local accounting; OpenRouter's per-key credit limit is the backstop (D2, D3).
- Body logging: never, in v1 (D15).
