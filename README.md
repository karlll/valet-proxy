# valet

`valet` lets agents call [OpenRouter](https://openrouter.ai) through an OpenAI-compatible
API without ever holding your OpenRouter key. It runs on your machine and listens on
`127.0.0.1:8080`. Each agent gets its own low-value proxy token, which valet swaps for the
real key on every request. The key stays in the valet process: never in an agent's
config, environment, logs or error messages. Like a valet key, the token does one limited
job and can be taken back.

It serves programs on the same machine and agents in a browser tab, such as
[waos](https://waos.computer). It answers CORS for the browser origins you list.

What it does:

- `POST /v1/chat/completions`, `POST /v1/responses` and `GET /v1/models`, streamed and
  not, with Host, Origin, CORS and token checks and upstream time limits.
- Per client: the browser origins its token may be used from, the models and paid
  extras it may call (`/v1/models` lists only those), and a request rate.
- An access log naming client and model, as text or JSON.
- `valet token new` to make tokens; clients, origins and the key
  [reload on SIGHUP](#reloading-the-config) without a restart.
- [Runs as a service](#run-as-a-service) under launchd or systemd, and serves
  [Docker Desktop containers](#from-a-docker-desktop-container).

valet listens on loopback only, and reads the key from an environment variable or a
file.

## Quick start

### 1. Install

valet is the crate [`valet-proxy`](https://crates.io/crates/valet-proxy) on crates.io;
the binary it installs is `valet`. It runs on macOS and Linux; Windows is not
supported. It needs Rust 1.85 or newer ([rustup](https://rustup.rs)).

```sh
cargo install valet-proxy
valet --version
```

This puts `valet` in `~/.cargo/bin`. To upgrade, run `cargo install valet-proxy` again:
it replaces `valet` when crates.io has a newer version. A running valet keeps the old
binary until you restart it.

To run unreleased code from the repository instead,
`cargo install --git https://github.com/karlll/valet-proxy`, or `cargo install --path .`
in a checkout. To build without installing, `cargo build --release` gives
`target/release/valet`.

### 2. Give valet the OpenRouter key

valet reads the key from **one** place, named in the config: an environment variable
(`key_env`) or a file (`key_file`). A key file must be readable by you alone:

```sh
mkdir -p ~/.config/valet
printf %s 'sk-or-v1-…' > ~/.config/valet/openrouter.key
chmod 600 ~/.config/valet/openrouter.key
```

Consider setting a credit limit on this key in OpenRouter's dashboard. valet has no
spending limits of its own, and the limit caps what any token can spend.

### 3. Make a proxy token

One token per client (an agent, a program). Name the client:

```sh
valet token new waos
```

```text
New token for "waos". It is shown only once; valet stores only its hash.

    valet_5c0e…

Add this to valet.toml and restart valet (or send it SIGHUP):

[[client]]
name = "waos"
token_sha256 = "…"
models = ["*"]                 # narrow it: e.g. ["anthropic/claude-haiku-*"]
# origins = ["https://…"]      # for a browser client; also in [cors].origins
```

Give the `valet_…` token to the client and keep it somewhere safe: valet can't show it
to you again. The command reads and writes no files. To revoke a token, delete its
`[[client]]` block and restart valet, or reload it with `kill -HUP <pid>`.

### 4. Write the config

`~/.config/valet/valet.toml`:

```toml
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]          # accepted Host values

[upstream]
key_file = "/Users/you/.config/valet/openrouter.key"   # or: key_env = "OPENROUTER_API_KEY"
# Optional: how your calls show up on OpenRouter (sent as HTTP-Referer and X-Title).
# Clients can't set these; valet drops theirs.
# referer = "https://example.local"
# title = "valet"

[cors]
# Browser pages allowed to call valet, exactly as the browser sends Origin.
origins = ["https://waos.computer", "http://localhost:5173"]

# The block `valet token new` printed in step 3:
[[client]]
name = "waos"
token_sha256 = "…"
models = ["*"]                      # model ids this client may call; `*` matches anything
origins = ["https://waos.computer"] # a browser client: its token works only from here
```

Unknown keys are an error, so a typo doesn't silently turn a setting off.

#### What each client may do

A `[[client]]` has a name, its token's hash, and four keys that limit it. For example, a
local program and agents in waos:

```toml
[[client]]
name = "cli"                          # a local program: no origins, so no Origin allowed
token_sha256 = "…"
origins = []
models = ["anthropic/*", "openai/gpt-*"]
extras = ["web_search"]               # may use :online and web search
requests_per_minute = 60

[[client]]
name = "waos"                         # agents in waos: only from these pages
token_sha256 = "…"
origins = ["https://waos.computer", "http://localhost:5173"]
models = ["anthropic/claude-haiku-*"]
requests_per_minute = 20
```

`origins` (default none) are the browser pages the token may be used from; each must
also be in `[cors].origins`. A client without origins is a local program, and a request
with an `Origin` is refused; a client with origins is refused without one of them. So a
token taken from a browser page doesn't work from `curl`, and a local program's token
doesn't work from a web page.

Each `[[client]]` needs `models`: the model ids it may call, where `*` matches any run of
characters (`anthropic/*`, `openai/gpt-*`), or `["*"]` for every model. A client
without it doesn't load, and the error says what to add. A chat or Responses request
must name a model, and every model in it (`model` and the fallback list `models`) must
match. Suffixes are matched separately: `:free`, `:floor` and `:exacto` are always
allowed; others need an `extras` entry.

Each client may make `requests_per_minute` requests (default 60), refilled
continuously, so a burst of up to that many is fine. Every response to a valid token
carries `x-ratelimit-remaining` (requests left now) and `x-ratelimit-reset` (seconds
until the full allowance is back); over the limit, valet answers 429 with `retry-after`.
Only requests valet would forward count: a refused one costs nothing.

`extras` (default none) allows paid add-ons: `web_search` (the `:online` suffix, the
`web` plugin, `web_search_options` and web-search tools), `nitro` (the `:nitro` suffix),
`plugin:<id>` for another plugin, `tool:<type>` for a built-in tool type other than
`function` (e.g. `tool:openrouter:datetime`). A request using anything else is refused
with 403, and the message names the entry that would allow it.

valet checks only what a request asks for. Plugins you enable for the key in
OpenRouter's account settings (web search on every request, for example) apply to every
call, and valet can't see or refuse them: keep them off there, and allow extras per
client here instead. Other request fields pass through unchecked, so the key's credit
limit remains the backstop.

### 5. Run

```sh
valet                       # or: valet --config <path>
```

To keep it running in the background, see [Run as a service](#run-as-a-service).

valet logs one line per request to stderr: method, path, origin, client, model, git,
status, latency. The model is the one the request asked for (refused ones too), or `-` when
there is none; `git` is `read` or `push` for a git request and `-` otherwise. It never logs tokens, the key, or request and response bodies. `RUST_LOG=debug`
shows more. For a log collector, write JSON lines instead, one object per line with the
same fields at the top level:

```toml
[log]
format = "json"   # default "text"
```

### 6. Call it

From a program on the same machine. Use the address `127.0.0.1`, not `localhost`:
valet answers a `Host` it doesn't know with 421.

```sh
curl -N http://127.0.0.1:8080/v1/chat/completions \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"model":"<model id>","stream":true,"messages":[{"role":"user","content":"Hello"}]}'
```

`<model id>` is any id from [openrouter.ai/models](https://openrouter.ai/models).

From a terminal in **waos**, with waos's `/bin/fetch`:

```sh
fetch -X POST -H 'Authorization: Bearer <token>' -H 'Content-Type: application/json' \
  -d '{"model":"<model id>","stream":true,"messages":[{"role":"user","content":"Hello"}]}' \
  http://127.0.0.1:8080/v1/chat/completions
```

### From a Docker Desktop container

Docker Desktop forwards `host.docker.internal` to the host's `127.0.0.1`, so a container
reaches the listener valet already has. valet answers that name with 421 until you add
it to the accepted `Host` values, with the same port, and restart valet:

```toml
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080", "host.docker.internal:8080"]

# A client for containers: no origins, since a container is not a browser and sends no Origin.
[[client]]
name = "container"
token_sha256 = "…"
models = ["anthropic/claude-haiku-*"]
```

Then, from inside the container:

```sh
curl -N http://host.docker.internal:8080/v1/chat/completions \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"model":"<model id>","stream":true,"messages":[{"role":"user","content":"Hello"}]}'
```

An OpenAI SDK in the container takes `http://host.docker.internal:8080/v1` as its base
URL.

- Not `127.0.0.1`: inside a container that is the container itself, not the host.
- Not a Unix socket mounted into the container: Docker Desktop shares the socket file,
  but a connection through it doesn't reach the host.
- Every container on this machine can then reach valet, but each still needs a token. Give
  containers their own client, so you can revoke it without touching the others.
  `.internal` names are private, so listing this one doesn't let a public web page reach
  valet.

This is tested with Docker Desktop on macOS. Docker Engine on Linux, without Docker
Desktop, doesn't forward `host.docker.internal` to the host's `127.0.0.1`, so the setup
above doesn't work there. A container started with `--network host` shares the host's
network instead, and reaches valet at `http://127.0.0.1:8080` like a local program, with
no change to `hosts`. That container can then reach every service on the host's
loopback, not only valet.

### The endpoints

| Endpoint | Notes |
|---|---|
| `POST /v1/chat/completions` | Streamed (`"stream": true`) or not |
| `POST /v1/responses` | OpenAI's Responses API, streamed or not. OpenRouter's is **stateless**: send the whole conversation in `input` each time. `previous_response_id` and `store: true` get a 400 from OpenRouter, passed on as is |
| `GET /v1/models` | OpenRouter's model list, reduced to the models this token may call (its `models`, and suffixes its `extras` allow); a query string such as `?category=programming` is passed on |

```sh
curl -N http://127.0.0.1:8080/v1/responses \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"model":"<model id>","stream":true,"input":"Hello"}'

curl http://127.0.0.1:8080/v1/models -H "Authorization: Bearer $TOKEN"
```

Every endpoint needs the token. Request and response bodies pass through unchanged,
except the `/v1/models` list, which valet filters.

`docs/openapi.json` describes these three endpoints as an OpenAPI 3.1 document: the
token, every error valet itself returns (status, `code`) and the rate-limit headers.
Bodies are OpenRouter's, so it names only the fields valet checks (`model`, `models`)
and links to OpenRouter's API reference for the rest. A client generated from it gets
exactly the three operations valet serves; one generated from OpenAI's spec also gets
many that valet answers with 404.

### OpenAI SDKs

Set the base URL to `http://127.0.0.1:8080/v1` and the API key to the proxy token:

```python
from openai import OpenAI
client = OpenAI(base_url="http://127.0.0.1:8080/v1", api_key="valet_…")
```

`scripts/sdk_check.py` runs five calls with the OpenAI Python SDK (chat and Responses,
each streamed and not, and the model list) and prints `ok` for each that works. It needs
the `openai` package, so use a throwaway venv:

```sh
python3 -m venv /tmp/valet-sdk-venv && /tmp/valet-sdk-venv/bin/pip install openai
/tmp/valet-sdk-venv/bin/python scripts/sdk_check.py      # self-contained: builds valet, fake upstream, no network
/tmp/valet-sdk-venv/bin/python scripts/sdk_check.py \
    --base-url http://127.0.0.1:8080/v1 --token "$TOKEN" --model <model id>   # your running valet, real OpenRouter
```

The second form makes real calls and spends a little credit.

### Time limits

valet waits at most 10 s to connect to OpenRouter (then 502), and 600 s for the response
to start (then 504 `upstream_timeout`, in OpenAI's error format). Once a response is
flowing, a silence of 120 s ends it: valet closes the connection, so the client sees a
stream that stops without its final event (or a body cut short), and valet logs
`upstream stream idle; cut`. OpenRouter's keep-alive comments count as activity, so a
slow model that is still thinking is not cut. The limits are fixed for now.

## Reloading the config

After editing `valet.toml` or the key file, tell valet to read them again instead of
restarting it:

```sh
kill -HUP <pid>                                  # valet run by hand
launchctl kill SIGHUP gui/$(id -u)/local.valet   # launchd (see Run as a service)
systemctl --user reload valet                    # systemd
```

valet reads and checks both exactly as at startup, then switches over:

- **Takes effect at once, for new requests:** `[[client]]` tables (added, removed,
  changed `models`, `extras`, `origins`, `requests_per_minute`), `[cors]`, `[upstream]`
  and the key. A removed client's token gets 401 on its next request; a stream it
  already has open runs to the end. Rate-limit counts carry over for clients that stay.
- **Needs a restart:** `[[listen]]` and `[log]`. valet keeps the running ones and logs
  `a change to [[listen]] needs a restart` (or `[log]`) at `warn`.
- **A file that doesn't load** (invalid config, unreadable key file) changes nothing:
  valet keeps serving with the config it has, and logs `reload failed` with the same
  message startup would print. The log line names the file and the setting that is
  wrong.

The key reloads only from `key_file`. With `key_env`, valet reads its own environment
again, which a running process can't change, so a reload keeps the same key; to rotate
the key without a restart, use `key_file`.

## Run as a service

valet can run in the background, started at login and restarted if it stops: a launchd
user agent on macOS, a systemd user unit on Linux. Both files are in
[`packaging/`](packaging/); there is no installer, the steps below are all of it.

A service doesn't get your shell's environment variables, so give valet the key from a
file: `key_file` in `[upstream]` (step 2 of the quick start), not `key_env`. Both
files run `~/.cargo/bin/valet`, where `cargo install` puts it (step 1 of the quick
start).

### macOS (launchd)

The agent is labelled `local.valet`. launchd doesn't expand `~`, so the plist names
`/Users/YOU/…`; the `sed` fills in your user name.

```sh
# Install and start (it also starts at every login)
sed "s|/Users/YOU|$HOME|g" packaging/launchd/local.valet.plist \
  > ~/Library/LaunchAgents/local.valet.plist
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.valet.plist

# Check it: the log, and launchd's view (state, pid, last exit code)
tail -f ~/Library/Logs/valet.log
launchctl print gui/$(id -u)/local.valet | grep -E 'state|pid|last exit'

# Reload the config and key after editing valet.toml or the key file
launchctl kill SIGHUP gui/$(id -u)/local.valet

# Restart (needed for a [[listen]] or [log] change, or a new valet binary)
launchctl kickstart -k gui/$(id -u)/local.valet

# Stop and remove
launchctl bootout gui/$(id -u)/local.valet
rm ~/Library/LaunchAgents/local.valet.plist
```

The agent has `KeepAlive`, so launchd starts valet again whenever it exits; to stop
it, `bootout` it, don't `kill` it. The log file grows without limit; empty it with
`: > ~/Library/Logs/valet.log` when you like.

### Linux (systemd)

A user unit, run as you. `%h` in the unit is your home directory.

```sh
# Install and start (it also starts at every login)
mkdir -p ~/.config/systemd/user
cp packaging/systemd/valet.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now valet

# Check it
systemctl --user status valet
journalctl --user -u valet -f

# Reload the config and key (sends SIGHUP)
systemctl --user reload valet

# Restart (needed for a [[listen]] or [log] change, or a new valet binary)
systemctl --user restart valet

# Stop and remove
systemctl --user disable --now valet
rm ~/.config/systemd/user/valet.service
systemctl --user daemon-reload
```

A user unit runs while you are logged in. To keep it running without a login session,
`loginctl enable-linger $USER`.

## Browsers and Chrome's "Loopback network" permission

When a page on a public site, such as `https://waos.computer`, first calls valet, Chrome
asks whether the site may access **Loopback network**. Until you answer, the request
waits, and valet doesn't see it. If you block it, the agent sees a network error, and valet
logs nothing, because the request never left the browser.

- **Grant it before you start an agent**, so the agent's first call doesn't sit waiting
  on the prompt and time out.
- The permission belongs to the site, not to one program. Every program on that site can
  then reach every service on your machine's loopback addresses, not just valet.
- **To take it back:** click the site-information icon at the left of the address bar →
  Site settings → Loopback network → Ask or Block.

A page served from a loopback origin itself, such as the waos dev server on
`http://localhost:5173`, is never asked.

## When something doesn't work

| What the client sees | Likely cause |
|---|---|
| `upstream.key_env looks like the key itself` (or `key_file`), or `<looks like a key; not shown>` in an error | The key was pasted into `valet.toml`. Put the key in a file or an environment variable and name that in the config (step 2); valet never repeats the key in a message |
| `reload failed; keeping the running config` in valet's log | The edited config or key file doesn't load; the line names the file and the setting. valet still serves with the config it had. Fix the file and reload again |
| `a change to [[listen]] needs a restart` (or `[log]`) in valet's log | Those tables don't reload; the rest of the file did. Restart valet for them to take effect |
| Nothing answers on valet's port, valet run as a service | valet didn't start: its log (`~/Library/Logs/valet.log`, or `journalctl --user -u valet`) has the `valet: …` startup error, such as a config key that is wrong or a key file it can't read. `launchctl print gui/$(id -u)/local.valet` shows the last exit code |
| Network error from a browser page, nothing in valet's log | Loopback network permission blocked, or the prompt is still open |
| Network error from a browser page, `refused: preflight` in valet's log | The page sent a header not in `[cors].allow_headers` (the log names it) |
| Network error, `refused: Origin not allowed` in valet's log | The page's origin isn't in `[cors].origins`, exactly as written (scheme, host, port, no trailing slash) |
| 421 `misdirected_host` | The client used another name for valet, such as `localhost`; the message names the address to use. From a Docker container: `host.docker.internal:<port>` is not in `[[listen]].hosts` (see [From a Docker Desktop container](#from-a-docker-desktop-container)) |
| 401 `invalid_api_key` | Wrong or missing token, or its hash isn't in the config |
| 403 `model_not_allowed` | The request names no model, or a model (in `model` or `models`) outside the client's `models` |
| 403 `extra_not_allowed` | A suffix, plugin, tool type or `web_search_options` the client's `extras` don't allow; the message names the entry to add |
| 404 `not_found` | The path is not one of [the endpoints](#the-endpoints); an SDK's base URL must end in `/v1` |
| 400 `invalid_json` | A POST body that isn't a JSON object |
| 413 `body_too_large` | The request body is over 4 MiB, for example large images sent inline |
| 400 `invalid_request` | `model`, `models`, `plugins` or `tools` has the wrong JSON shape |
| 403 `origin_not_allowed`, `refused: origin not allowed for client` in valet's log | The token is valid but not from here: a browser page's origin isn't in that client's `origins`, or a local program used a browser client's token (or the reverse). The log names the client and origin |
| 429 `rate_limit_exceeded` | The client used up its `requests_per_minute`; wait `retry-after` seconds, or raise the limit |
| 502 `upstream_unreachable` | valet can't reach OpenRouter, or couldn't connect within 10 s |
| 502 `upstream_invalid_response`, `upstream model list not usable` in valet's log | OpenRouter's `/v1/models` answer was not a JSON list valet could filter, or was over 16 MiB |
| 504 `upstream_timeout` | OpenRouter sent no response within 600 s |
| A stream stops mid-response, `upstream stream idle; cut` in valet's log | OpenRouter sent nothing for 120 s, so valet closed the connection |

## Versions

valet follows [semantic versioning](https://semver.org/). The version covers what you
use: the command line, the `valet.toml` format, the HTTP behaviour (endpoints, status
and error codes) and the fields of the JSON log. The Rust library in the crate is
internal to the binary and not covered. Before 1.0, a breaking change or a new feature
raises the minor version, a fix the patch version.

`valet --version` prints the version you run.

## Changelog

See [`CHANGELOG.md`](CHANGELOG.md).

## License

MIT; see [`LICENSE`](LICENSE).
