---
id: "df3cf2fa-f279-4908-8bcb-00b13dadcecf"
number: 31
title: "Key pasted into the config is echoed in errors and logs"
createdAt: "2026-12-05T15:18:16.947533Z"
updatedAt: "2026-12-05T17:21:44.034727Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "config"
priority: "high"
order: 1
---

## Overview

A key pasted into `valet.toml` by mistake is repeated in valet's error messages, and with reload (M3) those land in the log file. S1 says the OpenRouter key reaches no log, so the errors must not echo config text that could be the key.

## Context

Not part of a milestone plan. Found on 2026-12-05 while extending `tests/no_key_leak.rs` for M3 T6 (#30). Pre-existing at startup (stderr). With `AppState::reload_from_file` (`src/lib.rs`) the same text is logged at `error` on SIGHUP, and under launchd it stays in `~/Library/Logs/valet.log`.

Reproduced against `target/debug/valet` with an `[upstream]` line of:

| Config line | Error printed |
|---|---|
| `key_env = "sk-or-v1-…"` | `environment variable sk-or-v1-… (upstream.key_env) is not set` |
| `key_file = "sk-or-v1-…"` | `cannot read key file sk-or-v1-… (upstream.key_file): No such file or directory` |
| `key_env = sk-or-v1-…` (unquoted) | TOML parse error with a source snippet: `5 \| key_env = sk-or-v1-…` |
| `key = "sk-or-v1-…"` | TOML parse error with a snippet: `5 \| key = "sk-or-v1-…"` |

Sources: `KeyError::EnvUnset`, `KeyError::FileRead` and `KeyError::Permissions` in `src/key.rs` print the configured name and path; `config::parse` in `src/config.rs` returns `toml::de::Error`'s `Display`, which includes the offending source line. valet never loaded these as the key, but the values are the key all the same.

Decided by Karl (2026-12-05): option 1, don't print values that look like keys, applied wherever config text is echoed (recorded as D39). Option 2 (dropping the TOML snippet) not taken; the snippet stays, redacted. The recommendation as written:
1. In `src/key.rs`, a configured `key_env` or `key_file` value that looks like a key (starts with `sk-`, or is longer than any sensible variable name or path and has no `/`) is not printed. The error says the value looks like the key itself, so the user knows to put a variable name or a path there.
2. In `config::parse`, report a TOML error as `line L, column C: <message>` without the source snippet (`toml::de::Error::span()` and `message()`). This costs a little readability for every parse error but means no config text is ever echoed.

## Requirements

- `src/key.rs`: errors never contain a `key_env` or `key_file` value that looks like a key; the message says what is wrong.
- `src/config.rs`: `parse` and validation errors keep line, column, message and snippet, with key-like tokens redacted (changed from "no source text" by Karl's choice).
- Out of scope: secrets other than the OpenRouter key; the content of error messages for valid-looking names and paths.

## Acceptance Criteria

- [x] Unit tests in `src/key.rs` and `src/config.rs` cover the four config lines in the table: each error is still useful (names `upstream.key_env`, `upstream.key_file`, or the line and column) and doesn't contain the value.
- [x] `tests/no_key_leak.rs`: a reload of a config with `key_env = "<TEST_KEY>"`, and one with the key unquoted, both in the captured logs, no leak.
- [x] `tests/cli.rs`: startup with `key_env = "<TEST_KEY>"` exits 1, and stderr doesn't contain the key.
- [x] Standard gates pass: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Examples

```text
$ valet --config valet.toml      # with key_env = "sk-or-v1-…"
valet: upstream.key_env looks like the key itself; set it to the name of the environment variable that holds the key
```

## Implementation notes

- `src/key.rs`: `looks_like_key` (starts `sk-`, at least 24 characters, only letters, digits, `-`, `_`), `redact_keys` (replaces each such token with `REDACTED` = `<looks like a key; not shown>`), `KeyError::LooksLikeKey` for a `key_env`/`key_file` that is itself a key; every `KeyError` message shows names and paths through `redact_keys`.
- `src/config.rs`: `parse` and `invalid()` (every validation message) pass through `redact_keys`.
- Tests:
  - `key::tests`: `a_key_given_as_key_env_or_key_file_is_not_repeated`, `a_key_inside_a_name_or_path_is_redacted`, `looks_like_key_and_redact_keys`.
  - `config::tests::a_key_pasted_into_the_config_is_not_repeated`: unquoted, under an unknown key, and in `cors.origins`.
  - `tests/no_key_leak.rs`: two more failed reloads, `key_env = "<TEST_KEY>"` and unquoted.
  - `tests/cli.rs::a_key_given_as_key_env_is_not_printed`.
- The four config lines from Context, run against the binary, now print:
  - `upstream.key_env looks like the key itself; set it to the name of the environment variable that holds the key`
  - the same for `key_file`, ending "the path of a file that holds the key"
  - the two TOML snippets, with `<looks like a key; not shown>` in place of the key.
- Docs: D39 in `docs/architecture.md` § 5, a note in § 4a, a README troubleshooting row.
- All four gates pass.