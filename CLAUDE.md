# CLAUDE.md

valet-proxy is a single-binary Rust proxy (crate `valet-proxy`, binary `valet`) with two
services, each on if configured. Inference: agents call OpenRouter through an
OpenAI-compatible API without ever holding the OpenRouter key. Clients (local programs,
agents in a browser tab such as waos, and sandboxes on explicitly configured listeners)
hold a revocable proxy token; valet checks it, swaps it for the real key, and streams the
upstream response back untouched. git: valet relays git's smart HTTP under `/git/<host>/…`
to listed public hosts, checking each client's rights by repository, so git in a browser
tab can clone and push. It listens on `127.0.0.1:8080` by default and answers CORS for
configured browser origins.

## Document map

All documentation lives in `docs/`. At the root, only `README.md`, `CHANGELOG.md` and this
file.

| Document | Holds |
|---|---|
| `docs/workflow.md` | The full milestone workflow; this file is the short version |
| `docs/PRD.md` | Goals, non-goals, requirements (F*, S*), threat model, risks |
| `docs/PLAN.md` | Milestones in outline: goal, scope, exit criteria, decisions needed |
| `docs/architecture.md` | The design and the **decisions table** (D*) |
| `docs/plan-template.md`, `docs/plans/mN.md` | One detailed plan per milestone |
| `docs/spikes/` | Experiments run before a plan: question, code, results, verdict |
| The board (Knutpunkt) | One card per task, with status |

**Precedence:** `architecture.md` and the current milestone plan win over `PRD.md` and
`PLAN.md`.

**Settled decisions are not changed silently.** If one looks wrong or blocks the work,
stop and explain the problem and the trade-off. Only when Karl agrees does it change,
and then the decisions table and the affected section change in the same commit.

## Workflow (short)

Phases per milestone, in order. No tasks before an approved plan, no code before the tasks exist.

1. **Discuss and analyze** scope, risks and the decisions listed in `PLAN.md`. Bring a
   recommendation for each decision. Questions that need evidence get a spike in
   `docs/spikes/`. Record each settled decision in `architecture.md` § 5 at once.
2. **Write `docs/plans/mN.md`** from the template. Status `draft` → `approved` (Karl
   agrees, open questions empty) → `in progress` → `done`.
3. **Create one board card per `### T<k>`**, in dependency order. Write the board number
   back into the plan's table and the task header.
4. **Implement task by task** (below).
5. **Exit check:** every exit criterion holds, Karl has seen the demo, reader docs
   describe what was built. Then the plan is `done`, with a Log entry on the demo.

### Working a task

1. Read the card and its plan section. Claim it (`ongoing`, assigned to the agent).
2. Small steps; each builds and passes the tests. Run all gates before calling it done.
3. Update reader documentation in the same change as the code that outdates it. A
   user-visible change also gets a line under `## [Unreleased]` in `CHANGELOG.md`, in
   the same commit (D40).
4. **Hand checks:** don't drive a GUI to verify. Write a numbered script for Karl: exact
   steps, expected outcome per step, contrast with the old behaviour, the step most
   likely to fail. The task stays open until Karl confirms. (Browser pages may be driven
   with the Chrome tools, but Chrome permission prompts and the waos exit demo are Karl's.)
5. Done only when every acceptance criterion holds: tick boxes, add implementation
   notes, update the plan's task table, commit with `#<board number> done: …`.

When work shows a task is wrong or incomplete, change the plan section and the card
together, with a dated line in the plan's Log. Discoveries outside the current task get
their own card (Context starts `Not part of a milestone plan` and says where it came from).

## Releasing

`scripts/release.sh <patch|minor|major|X.Y.Z>` checks the tree and the changelog, runs the
gates, then `cargo release` (`release.toml`), which asks before it bumps `Cargo.toml` and
`Cargo.lock`, dates the "Unreleased" section, builds the binaries (`scripts/build-dist.sh`,
from the hook in `release.toml`: macOS here, signed and notarised; Linux static in Docker),
commits `Release X.Y.Z` and tags `vX.Y.Z`. `scripts/build-dist.sh --no-notarize` alone is
a dry run. `--publish`, with a level or alone for the version tagged at HEAD, pushes `main`
and the tag, runs `cargo publish` and creates the GitHub release with the files in
`target/dist/vX.Y.Z/` (`scripts/github-release.sh`); it is Karl's to run. Before 1.0 a
breaking change or a feature bumps the minor version, a fix the patch (D40).

## The board

Knutpunkt, through the `knutpunkt` skill's `kp` CLI run from this repo (it finds the
board by project path). Task files live in `docs/tasks/` and are committed; never edit
them by hand. If `kp where` finds no board, start it from the Knutpunkt checkout:
`java -jar build/knutpunkt-0.10.0.jar /Users/karl/Projects/valet-proxy/docs/tasks --port=8086 --project-path=/Users/karl/Projects/valet-proxy --title=valet-proxy`.

Card title `M<n>: <title>` (under ~70 characters). Categories: the milestone
(`m0`, `m1`, `m2`, `m3`, `spike`, or `standalone`) plus one area: `config`, `pipeline`, `cors`,
`upstream`, `cli`, `logging`, `packaging`, `docs`.

Card body, house structure: `## Overview`, `## Context` (plan section, dependencies,
existing files and symbols, decisions still needed with a recommendation),
`## Requirements` (exact paths and symbols; what is out of scope), `## Acceptance Criteria`
(checkable; tests named; standard gates; labelled hand checks), `## Examples`.

## Commands

Run all four before calling a task done:

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Hard constraints

- **The OpenRouter key never reaches a client or a log**: not in responses, error bodies,
  headers or any log level. It lives in a secret type with no `Debug`/`Display` (S1).
- **Check order is fixed** (S12, architecture § 2): `Host`, `Origin`, preflight, path and
  method, token, client origin rule, body checks, rate limit, then upstream.
- **Outgoing headers are an allowlist** (architecture § 3); never copy client headers.
- **The inference upstream is fixed in config**; nothing from the request picks host,
  scheme or port. Only the git relay takes a host from the request, and only a listed
  one, by `https:`, at a public address (S13, D45). Its code never has access to the
  OpenRouter key (S15).
- **Origins are exact strings**: never `*`, `null` or a pattern (S11).
- **Responses are streamed untouched**; no buffering of the full response. The one
  exception is `/v1/models`, filtered per client (D32).
- **No prompt or completion bodies in logs** (D15).
- **Fail closed:** a missing or unreadable key, or invalid config, stops startup.
