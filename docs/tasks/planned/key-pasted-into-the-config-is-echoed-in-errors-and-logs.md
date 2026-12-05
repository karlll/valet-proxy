---
id: "df3cf2fa-f279-4908-8bcb-00b13dadcecf"
number: 31
title: "Key pasted into the config is echoed in errors and logs"
createdAt: "2026-12-05T15:18:16.947533Z"
updatedAt: "2026-12-05T15:18:30.913364Z"
assignees: []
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

Recommendation, still to be decided with Karl:
1. In `src/key.rs`, a configured `key_env` or `key_file` value that looks like a key (starts with `sk-`, or is longer than any sensible variable name or path and has no `/`) is not printed. The error says the value looks like the key itself, so the user knows to put a variable name or a path there.
2. In `config::parse`, report a TOML error as `line L, column C: <message>` without the source snippet (`toml::de::Error::span()` and `message()`). This costs a little readability for every parse error but means no config text is ever echoed.

## Requirements

- `src/key.rs`: errors never contain a `key_env` or `key_file` value that looks like a key; the message says what is wrong.
- `src/config.rs`: `parse` errors carry line, column and message but no source text.
- Out of scope: secrets other than the OpenRouter key; the content of error messages for valid-looking names and paths.

## Acceptance Criteria

- [ ] Unit tests in `src/key.rs` and `src/config.rs` cover the four config lines in the table: each error is still useful (names `upstream.key_env`, `upstream.key_file`, or the line and column) and doesn't contain the value.
- [ ] `tests/no_key_leak.rs`: a reload of a config with `key_env = "<TEST_KEY>"`, and one with the key unquoted, both in the captured logs, no leak.
- [ ] `tests/cli.rs`: startup with `key_env = "<TEST_KEY>"` exits 1, and stderr doesn't contain the key.
- [ ] Standard gates pass: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Examples

```text
$ valet --config valet.toml      # with key_env = "sk-or-v1-…"
valet: upstream.key_env looks like the key itself; set it to the name of the environment variable that holds the key
```