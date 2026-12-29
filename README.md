# valet

`valet` is a local proxy for agents. It runs on your machine, listens on
`127.0.0.1:8080`, and serves two things, either or both:

- **Models:** agents call [OpenRouter](https://openrouter.ai) through an
  OpenAI-compatible API without ever holding your OpenRouter key. Each agent gets its own
  low-value proxy token, which valet swaps for the real key on every request. The key
  stays in the valet process: never in an agent's config, environment, logs or error
  messages. Like a valet key, the token does one limited job and can be taken back.
- **git:** git in a browser tab, such as in [waos](https://waos.computer), clones from and
  pushes to GitHub and the other hosts you list, which a browser can't reach directly.
  Each client reaches only the repositories you give it, for reading or for pushing. See
  [git through valet](#git-through-valet).

It serves programs on the same machine and agents in a browser tab. It answers CORS for
the browser origins you list.

What it does:

- `POST /v1/chat/completions`, `POST /v1/responses` and `GET /v1/models`, streamed and
  not, with Host, Origin, CORS and token checks and upstream time limits.
- git's smart HTTP, streamed both ways, to the hosts you list, at public addresses only.
- Per client: the browser origins its token may be used from, the models and paid
  extras it may call (`/v1/models` lists only those), the repositories it may read or
  push to, and request rates.
- An access log naming client, model and git access, as text or JSON.
- `valet init` to write a first config, and `valet token new` to make more tokens;
  clients, origins, git rights and the key [reload on SIGHUP](#reloading-the-config)
  without a restart.
- [Runs as a service](#run-as-a-service) under launchd or systemd, and serves
  [Docker Desktop containers](#from-a-docker-desktop-container).

valet listens on loopback only, and reads the OpenRouter key from an environment
variable or a file.

## Quick start

### 1. Install

valet runs on macOS and Linux; Windows is not supported. Each
[release](https://github.com/karlll/valet-proxy/releases) has a ready-built `valet` for
macOS on Apple silicon and for Linux on x86-64, so you don't need Rust.

**A built binary.** Download the archive for your system and `SHA256SUMS`, check it, and
put `valet` on your `PATH`. On macOS:

```sh
curl -fLO https://github.com/karlll/valet-proxy/releases/latest/download/valet-macos-arm64.tar.gz
curl -fLO https://github.com/karlll/valet-proxy/releases/latest/download/SHA256SUMS
shasum -a 256 -c --ignore-missing SHA256SUMS
tar -xzf valet-macos-arm64.tar.gz
mkdir -p ~/.local/bin && mv valet-macos-arm64/valet ~/.local/bin/
valet --version
```

On Linux, the same with `valet-linux-x86_64` in place of `valet-macos-arm64`, and
`sha256sum -c --ignore-missing SHA256SUMS` to check it. If `valet --version` says
`command not found`, add `~/.local/bin` to your `PATH`.

- The macOS binary is signed and notarised by Apple, so it runs from a download without
  a Gatekeeper warning. The first time it runs, macOS checks it online.
- The Linux binary is static: it needs no libraries, only the system's CA certificates
  (Debian and Ubuntu: `apt install ca-certificates`). Without them valet doesn't start,
  and says so.
- Each archive has the README, the licence, and `THIRD-PARTY-NOTICES.txt` for everything
  compiled into the binary.

To upgrade, download the new archive and replace the binary. A running valet keeps the
old binary until you restart it.

**With cargo.** valet is also the crate
[`valet-proxy`](https://crates.io/crates/valet-proxy) on crates.io; the binary it
installs is `valet`. It needs Rust 1.85 or newer ([rustup](https://rustup.rs)).

```sh
cargo install valet-proxy
valet --version
```

This puts `valet` in `~/.cargo/bin`. To upgrade, run `cargo install valet-proxy` again:
it replaces `valet` when crates.io has a newer version.

To run unreleased code from the repository instead,
`cargo install --git https://github.com/karlll/valet-proxy`, or `cargo install --path .`
in a checkout. To build without installing, `cargo build --release` gives
`target/release/valet`.

### 2. Write a first config

`valet init` writes `~/.config/valet/valet.toml` for waos, with a client per service and
a new token for each. Say which services:

```sh
valet init --openrouter --git      # or only one of them
```

```text
Wrote /Users/you/.config/valet/valet.toml for OpenRouter and git, for https://waos.computer.
Each token below is shown only this once; valet stores only its hash.

OpenRouter: in waos, use this token as the API key, with the base URL http://127.0.0.1:8080/v1:

    valet_5c0e…

valet does not start until the OpenRouter key is in /Users/you/.config/valet/openrouter.key, readable by you alone:

    printf %s 'sk-or-v1-…' > /Users/you/.config/valet/openrouter.key
    chmod 600 /Users/you/.config/valet/openrouter.key

git: in waos, run these; the second line holds the token:

    git config --global url.http://127.0.0.1:8080/git/github.com/.insteadOf https://github.com/
    git config --global http.http://127.0.0.1:8080/.extraHeader "X-Valet-Token: valet_9755…"

The client "waos-git" may clone and fetch every public repository on github.com.
…
```

- The config has one client per service, `waos-openrouter` and `waos-git`, both for the
  browser origin `https://waos.computer` only. The OpenRouter client may call every model;
  the git client may clone every public repository on github.com and push to none,
  unless you add `--push` (below; [Logins](#logins) says why). Change the rest in the file: [The config](#the-config) and [git through valet](#git-through-valet) say how.
- Keep the printed lines until you have pasted them: valet stores only the tokens'
  hashes, and can't show a token again.
- To push from waos, add `--push <owner>/<repo>` to `--git`: the git client may then
  push to that one repository on github.com, with a GitHub token valet holds in
  `github.token` next to the config. `valet init` never asks for the token or writes
  the file; it says how to create a fine-grained token (Contents: Read and write, that
  repository only) and store it with `chmod 600`. valet does not start until the file
  is there. On other repositories the git client then sends no login at all, so it
  can't read other private ones.
- The file is readable by you alone, and its directory too. `valet init` never changes an
  existing config: if the file is there, it stops and changes nothing. `--config <path>`
  writes another file.

### 3. Give valet the OpenRouter key

Skip this for git only. valet reads the key from **one** place, named in the config: a
file (`key_file`, as `valet init` writes) or an environment variable (`key_env`). A key
file must be readable by you alone:

```sh
printf %s 'sk-or-v1-…' > ~/.config/valet/openrouter.key
chmod 600 ~/.config/valet/openrouter.key
```

Consider setting a credit limit on this key in OpenRouter's dashboard. valet has no
spending limits of its own, and the limit caps what any token can spend.

### 4. Run

```sh
valet                       # or: valet --config <path>
```

To keep it running in the background, see [Run as a service](#run-as-a-service).

Without a config file, valet says so and points to `valet init`.

valet logs one line per request to stderr: method, path, origin, client, model, git,
credential, status, latency. The model is the one the request asked for (refused ones
too), or `-` when there is none; `git` is `read` or `push` for a git request and `-`
otherwise; `credential` names the `[[git.credential]]` whose login valet sent, or `-`. It
never logs tokens, the key, logins, or request and response bodies. `RUST_LOG=debug`
shows more. For a log collector, write JSON lines instead, one object per line with the
same fields at the top level:

```toml
[log]
format = "json"   # default "text"
```

### 5. Call it

For git, see [git through valet](#git-through-valet). For models, from a program on the
same machine. Use the address `127.0.0.1`, not `localhost`:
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
except the `/v1/models` list, which valet filters. git's paths, under `/git/`, are in
[git through valet](#git-through-valet).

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

## The config

### The config file

valet reads `~/.config/valet/valet.toml`, or the file `--config <path>` names. `valet init`
writes a first one; you can also write it by hand. A config for models, with a browser
client:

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

# A block `valet token new` printed:
[[client]]
name = "waos"
token_sha256 = "…"
models = ["*"]                      # model ids this client may call; `*` matches anything
origins = ["https://waos.computer"] # a browser client: its token works only from here
```

`[upstream]` turns on the models, `[git]` turns on git ([git through valet](#git-through-valet));
a config needs one or both. Without `[upstream]`, valet needs no OpenRouter key, and the
`/v1` paths answer 404.

Unknown keys are an error, so a typo doesn't silently turn a setting off.

#### What each client may do

A `[[client]]` has a name, its token's hash, and keys that limit it: `origins`, `models`,
`extras` and `requests_per_minute` here, and the git keys in
[git through valet](#git-through-valet). For example, a local program and agents in waos:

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

A `[[client]]` for models needs `models`: the model ids it may call, where `*` matches
any run of characters (`anthropic/*`, `openai/gpt-*`), or `["*"]` for every model. A
client without it doesn't load, and the error says what to add, unless the client has git
rights: then it is a client for git only, and calls no models. A chat or Responses request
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

### More clients: `valet token new`

One token per client (an agent, a program). `valet init` made the first ones; make more
with `valet token new`, naming the client:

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
models = ["*"]                 # needs [upstream]; narrow it: e.g. ["anthropic/claude-haiku-*"]
# origins = ["https://…"]      # for a browser client; also in [cors].origins
# git_read = ["github.com/you/*"]    # repositories it may clone; needs [git]
# git_push = ["github.com/you/repo"] # repositories it may push to, and read
```

For a client for git only, delete the `models` line and set `git_read` or `git_push`.
Give the `valet_…` token to the client and keep it somewhere safe: valet can't show it
to you again. The command reads and writes no files. To revoke a token, delete its
`[[client]]` block and restart valet, or reload it with `kill -HUP <pid>`.

## git through valet

A browser can't talk to GitHub's git endpoints: they send no CORS headers, so the browser
withholds their answers. With `[git]` in the config, valet relays git's smart HTTP
requests to the hosts you list and answers CORS for your origins, so git in a browser
tab, such as in waos, clones, fetches and pushes. git itself is unchanged; it only talks
to valet instead of the host.

valet checks every git request against the client's rights, by repository, then streams
it to the host by `https:` and streams the answer back. It never reads a pack into memory,
however large.

### The config

`valet init --git` writes this part. By hand:

```toml
[[listen]]
address = "127.0.0.1:8080"          # with [git], valet must listen on loopback
hosts = ["127.0.0.1:8080"]

[git]
hosts = ["github.com", "codeberg.org"]   # the hosts git may reach through valet

[cors]
origins = ["https://waos.computer"]

[[client]]
name = "waos-git"
token_sha256 = "…"
origins = ["https://waos.computer"]
git_read = ["github.com/*", "codeberg.org/you/*"]
git_push = ["github.com/you/scratch", "github.com/you/notes-*"]
git_requests_per_minute = 300
```

- `[git].hosts` are names, with `:port` if it isn't 443, never IP addresses. valet
  connects to them by `https:` only, and only at public addresses: a name that resolves to
  a loopback or private address is refused, so a page can't use valet to reach your
  network.
- `git_read` and `git_push` are `host/path` patterns of the repositories the client may
  clone and fetch, or push to. `*` matches any run of characters, so `github.com/you/*`
  is every repository of `you`. The host must be in `[git].hosts`; case matters; a
  trailing `.git` doesn't. `git_push` includes reading. Both default to none.
- A client may have git rights, `models`, or both. One client per service, as
  `valet init` makes them, lets you revoke one without the other.
- `git_requests_per_minute` (default 300) counts git requests apart from
  `requests_per_minute`, so clones don't use up a client's model calls. A clone or push
  takes about three requests. Over the limit, git gets 429 with `retry-after`.
- `origins` works as for models: a client with `https://waos.computer` is refused
  without that `Origin`. For git run on this machine, such as from a terminal, make a
  client without `origins`.

Rights are by repository, not by branch: a client that may push to a repository may push
to every branch the login allows. Keep `git_push` to single repositories where you can.

### Point git at valet

In waos, or wherever the client's git runs, two settings per valet; `valet init` prints
them with the token filled in:

```sh
git config --global url.http://127.0.0.1:8080/git/github.com/.insteadOf https://github.com/
git config --global http.http://127.0.0.1:8080/.extraHeader "X-Valet-Token: valet_…"
```

1. `insteadOf` sends every `https://github.com/…` URL to valet, as
   `http://127.0.0.1:8080/git/github.com/…`. You keep using GitHub's URLs:
   `git clone https://github.com/you/repo`.
2. `extraHeader` adds the valet token to every request to valet. The token is in a
   header and not in the URL, so it doesn't show in `git remote -v`, in git's messages or
   in valet's log.

For each further host, repeat the first line with its name.

### Logins

Public repositories need no login, so cloning and fetching them works with nothing
secret in the client but the valet token. Private repositories and pushing need the
host's login. Let valet hold it: the client never sees it, and it is the only safe way
in a sandbox such as waos.

**In a sandbox, don't store a host login.** git would keep it in a file every program
there can read, and an agent that reads it can use it directly, without valet and its
rights, for example through the host's API.

#### Tokens held by valet

A `[[git.credential]]` names a host's token, the repositories it is for and the clients
that may use it:

```toml
[git]
hosts = ["github.com"]

[[client]]
name = "waos-git"
token_sha256 = "…"
origins = ["https://waos.computer"]
git_read = ["github.com/*"]
git_push = ["github.com/you/scratch"]

[[git.credential]]
name = "github"                       # shown in messages and the access log
repos = ["github.com/you/scratch", "github.com/you/private-*"]
clients = ["waos-git"]
token_file = "/Users/you/.config/valet/github.token"
# username = "x-access-token"         # the default; see below
```

`valet init --git --push <owner>/<repo>` writes such a config for one repository.

- **The token** is alone on one line in `token_file`, readable by you alone
  (`chmod 600`), as for the OpenRouter key. valet reads it at start, and doesn't start
  if it can't; a reload reads it again, and keeps the running tokens if it can't. On
  GitHub, make a fine-grained token limited to those repositories, with "Contents: Read
  and write" to push or "Read-only" to read. valet never shows the token: not in a
  response, a message or the log.
- **Where it goes.** valet sends the token, as the host's login, on a request by a
  client named in `clients` to a repository in `repos`, and only once the client's own
  `git_read` or `git_push` allows the request. A broad `git_read` such as
  `github.com/*` doesn't open every repository the token can read, and a client that
  isn't named never gets it. If several credentials fit, the first in the file is used.
  The access log's `credential` field names the one sent, or `-`.
- **A client named in a credential never sends its own login**, on any repository:
  valet drops it. On a repository no credential covers, the host gets no login at all,
  so the client reaches public repositories only. When the host then wants a login,
  valet answers 502 with a `valet:` line instead of passing on the 401, so git doesn't
  ask for one (see [When something doesn't work](#when-something-doesnt-work)).
- **`username`** is sent with the token. GitHub and Gitea take any, so the default
  `x-access-token` does; GitLab wants `oauth2`; Bitbucket wants your user name.
- A client named in no credential works as without one: valet passes on whatever login
  its git sends.

#### Outside a sandbox

For git on your own machine, you can also let git hold a login per host, with a client
named in no credential:

```sh
git config --global credential.http://127.0.0.1:8080/git/github.com.helper "store --file=$HOME/.git-credentials-github.com"
```

git then asks once for a user name and password: give the host's user name and an
access token, on GitHub a fine-grained one limited to the repositories you mean, with
"Contents: Read and write" to push. Use one helper per host and no general
`credential.helper`: git tells logins apart by scheme, host and port, and through valet
every host has the same ones, `http://127.0.0.1:8080`, so with a general helper git would
send your GitHub login to every other host behind valet. For a host with a port, write
the `:` before the port as `%3A` in this line, since git percent-encodes the path when it
matches it: `credential.http://127.0.0.1:8080/git/git.example.com%3A8443.helper`.

valet never logs a login, the `X-Valet-Token` header, a request's query or its body.

### What it doesn't do

- **Only git's smart HTTP:** `info/refs`, `git-upload-pack` and `git-receive-pack`. No
  SSH, no `git://`, no dumb HTTP, no Git LFS, and no host APIs (pull requests, issues).
  Anything else under `/git/` is 404.
- **Only listed, public hosts:** no self-hosted server on your network, and no IP
  addresses.
- **No redirect to another host.** A repository moved within its host is followed; one
  that now lives on another host is refused with the new host's name, so you can use that
  URL instead.

### Time limits

As for models: 10 s to connect (then 502), and 600 s, from the end of the request body,
for the host's answer to start (then 504). A silence of 120 s also ends a request: while
git is still sending, as a 504; once the answer is flowing, by closing the connection, so
a stalled push or clone doesn't hang. There is no limit on size or total time.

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
  changed `models`, `extras`, `origins`, rates, git rights), `[cors]`, `[upstream]`,
  `[git]` with its `[[git.credential]]` tables and their token files, and the key. A
  reload may turn either service on or off. A removed client's token gets 401 on its next request; a stream it
  already has open runs to the end. Rate-limit counts carry over for clients that stay.
- **Needs a restart:** `[[listen]]` and `[log]`. valet keeps the running ones and logs
  `a change to [[listen]] needs a restart` (or `[log]`) at `warn`.
- **A file that doesn't load** (invalid config, unreadable key or token file) changes
  nothing, the held tokens included:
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
file: `key_file` in `[upstream]` (step 3 of the quick start), not `key_env`. Both
files run `~/.cargo/bin/valet`, where `cargo install` puts it. For a downloaded binary,
change that path to where you put it, such as `~/.local/bin/valet`, before installing
the file.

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
| `upstream.key_env looks like the key itself` (or `key_file`), or `<looks like a key; not shown>` in an error | The key was pasted into `valet.toml`. Put the key in a file or an environment variable and name that in the config (step 3 of the quick start); valet never repeats the key in a message |
| `token file … (git.credential "…")` at startup, or in a `reload failed` line | A held token's file is missing, readable by others (`chmod 600`), empty, or holds more than the token on one line |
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
| `valet: cannot set up TLS: no CA certificates were found on this system` at startup | Install the system's CA certificates (Debian and Ubuntu: `apt install ca-certificates`) |

git prints valet's reason after `remote: valet:`:

| What git prints | Likely cause |
|---|---|
| `wrong or missing token; set http.http://127.0.0.1:8080/.extraHeader to "X-Valet-Token: …"` | The `extraHeader` setting is missing, has another token, or names valet by another address than the one git uses |
| `this token is not allowed from this origin` | The client's `origins` don't match where git runs: a browser client's token from a terminal, or the reverse |
| `<host> is not in [git].hosts` | Add the host to `[git].hosts`, and a right for it to the client |
| `waos-git may not read github.com/you/repo` (or `push to`) | The client's `git_read` or `git_push` doesn't cover the repository. A push needs `git_push`, already for its first request |
| `<host> has no public address` | The name resolves only to loopback, private or other non-public addresses; valet doesn't connect there |
| `not a git request, or [git] is not configured` (404) | The config has no `[git]`, or the URL isn't one of git's smart HTTP requests (SSH, LFS and host APIs aren't relayed) |
| `too many git requests; try again in <n> s` | The client used up its `git_requests_per_minute` |
| `<host> redirects to another host, <other>; use that URL instead` | The repository moved to another host; clone it from there (the host must be listed) |
| `cannot reach <host>` (502), or `<host> did not answer in time` (504) | The host is down or unreachable, or nothing moved for 120 s |
| `<host> refused the login of credential <name>; check its token_file` (502) | The held token is wrong, expired, revoked or without access to the repository, or `username` doesn't suit the host. Put a working token in the file and reload |
| `Write access to repository not granted.` (403, without `valet:`), and `git host forbade a request with the held login` in valet's log | GitHub's answer when a held token was revoked or deleted, or lacks "Contents: Read and write" for the repository. The log line names the credential. Put a working token in its `token_file` and reload |
| `<host> wants a login for <repo>, and no [[git.credential]] covers it for this client` (502) | The repository is private, or it is a push, and the client is named in a credential whose `repos` don't cover it. Add the repository to that credential's `repos`, or a credential for it |
| A login prompt, or `Authentication failed`, without `valet:` | The repository is private, or it is a push, and the client is named in no `[[git.credential]]`: the host wants a login (see [Logins](#logins)). With a helper outside a sandbox, the stored token is wrong, expired or without access; correct it in `~/.git-credentials-<host>` |
| A browser page's git gets a network error, nothing in valet's log | As for models: Chrome's loopback permission, or the page's origin isn't in `[cors].origins` |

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
