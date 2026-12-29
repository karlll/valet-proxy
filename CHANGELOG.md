# Changelog

All notable changes to valet are written here, in the form of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). This project follows
[semantic versioning](https://semver.org/); see D40 in `docs/architecture.md` for what
the version covers.

## [Unreleased]

## [0.4.0] - 2026-12-29

### Added

- `[[git.credential]]` in the config: a git host's token in a `token_file` (mode
  `0600`), the repositories it is for and the clients that may use it. valet reads the
  file at start and on SIGHUP, and refuses to start, or keeps the running config, if it
  cannot. The `valet listening` and `config reloaded` log lines have a `credentials`
  count.
- valet sends a held token to the git host: for a request by a client named in a
  credential's `clients`, to a repository in its `repos`, the first such credential's
  login goes to the host as `Authorization: Basic`. Such a client's own `Authorization`
  is never forwarded, on any repository. If the host then answers 401, valet answers
  502 with a `valet:` line naming the credential (or saying none covers the
  repository), without `WWW-Authenticate`, so git does not ask for a login. Clients
  named in no credential work as before. The access log has a `credential` field.
- When a git host answers a held token with 403, as GitHub does for a revoked or deleted
  token on a push, valet passes the 403 on and logs `git host forbade a request with the
  held login` at `warn`, naming the credential.
- `valet init --git --push <owner>/<repo>` lets the git client push to that repository
  on github.com with a token valet holds: it adds `git_push` and a `[[git.credential]]`
  whose `token_file` is `github.token` next to the config, and prints how to create a
  fine-grained token and store it with `chmod 600`. It never reads or writes the token.
- Error and log messages that quote config text or an HTTP client error now hide git
  hosts' tokens too (GitHub `ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`,
  GitLab `glpat-`, Bitbucket `ATBB`), as they hide OpenRouter keys; a failed reload's
  message also hides the running git tokens by value.

## [0.3.0] - 2026-12-28

### Added

- `docs/openapi.json`: an OpenAPI 3.1 description of valet's three endpoints, its
  error codes and rate-limit headers, for generating clients and API references.
- A git relay: with a `[git]` table listing hosts, and `git_read` or `git_push` on a
  client, git clones from and pushes to those hosts through
  `/git/<host>/<repository>`, with the token in `X-Valet-Token`. valet connects only to
  public addresses, passes only git's headers, and streams both ways. A repository moved within its host
  is answered with a redirect to its new valet URL, which git follows; a redirect to
  another host is refused. Git requests have their own rate limit per client,
  `git_requests_per_minute` (default 300). The README's "git through valet" says how to
  set it up; private repositories and pushing from a sandbox wait for logins held by
  valet.
- The access log has a `git` field: `read` or `push` for a git request, `-` for every
  other request, in text and JSON.
- `valet init [--git] [--openrouter] [--config <path>]` writes a first config for waos,
  for git (cloning public repositories on github.com, pushing nowhere), OpenRouter or
  both, and prints each token once with the settings to paste. It sets up no git login,
  since one stored in waos could be read by every program there. It never changes an
  existing file. Without a config, `valet` now says to run it.
- The `[[client]]` block from `valet token new` shows `git_read` and `git_push` as
  comments.
- Releases carry built binaries: macOS on Apple silicon, signed and notarised, and Linux
  on x86-64, static, needing only the system's CA certificates. Each comes with the
  licence notices of everything compiled into it, and `SHA256SUMS`.

### Fixed

- A client for models in a config without `[upstream]`, or git rights without `[git]`, is
  refused with a message that now says what to add. The `[[client]]` block from
  `valet token new` says that `models` needs `[upstream]`.
- On a system without CA certificates, valet stopped with a panic after logging that it
  was listening. It now stops before listening, with a message that says to install
  them.

## [0.2.0] - 2026-12-05

### Added

- A local proxy for OpenRouter's OpenAI-compatible API: clients hold a revocable proxy
  token, valet swaps it for the OpenRouter key, which never leaves the valet process.
  Listens on `127.0.0.1:8080` by default; the key comes from an environment variable or
  a file, and valet does not start without it.
- Endpoints `POST /v1/chat/completions` and `POST /v1/responses`, streamed and not,
  passed through unchanged; `GET /v1/models`, filtered to the models the token may call.
- Request checks: `Host` (421 for a name valet doesn't know), `Origin` and CORS for the
  browser origins listed in `[cors].origins`, and the token (401).
- Per client, in `[[client]]`: `origins` the token may be used from (a local program's
  token is refused from a web page, and the reverse), `models` it may call, paid
  `extras` it may use (web search, `:nitro`, plugins, built-in tools), and
  `requests_per_minute` (429 with `retry-after`, and `x-ratelimit-*` headers).
- Upstream time limits: 10 s to connect (502), 600 s for the response to start (504),
  and a stream silent for 120 s is cut.
- An access log line per request naming client and model, as text or JSON
  (`[log] format`); tokens, the key and request and response bodies are never logged.
- `valet token new <name>` makes a token and prints the `[[client]]` block for it.
- Reload on SIGHUP: clients, CORS origins, upstream settings and the key file take
  effect without a restart; a config that doesn't load leaves the running one in place.
- Service files for a launchd user agent (macOS) and a systemd user unit (Linux).
- Docker Desktop containers reach valet as `host.docker.internal` once that name is in
  `[[listen]].hosts`.
- A key pasted into the config instead of a variable name or file path is refused, and
  never repeated in the error.
- `valet --version` (`-V`).

[Unreleased]: https://github.com/karlll/valet-proxy/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/karlll/valet-proxy/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/karlll/valet-proxy/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/karlll/valet-proxy/tree/v0.2.0
