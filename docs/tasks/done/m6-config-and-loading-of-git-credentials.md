---
id: "348d4947-837a-43e5-9ec3-612625353095"
number: 49
title: "M6: Config and loading of git credentials"
createdAt: "2026-12-28T19:58:23.187666Z"
updatedAt: "2026-12-28T20:04:12.072086Z"
assignees:
- "Claude Code"
categories:
- "m6"
- "config"
priority: "high"
order: 1
---

## Overview

`[[git.credential]]` loads and validates, its token files are read into a secret type at
startup and on SIGHUP, and `Live` holds them (D51, D54, D58, D59).

## Context

Plan section T1 in `docs/plans/m6.md` (Design: Files, Config, Credentials); decisions D51, D54, D58, D59 in `docs/architecture.md` § 5. No dependencies. Existing code: `Config`, `Git`, `Config::validate_git`, `check_git_pattern` (`src/config.rs`); `UpstreamKey`, `key::load`, `KeyError`, `redact_keys` (`src/key.rs`); `Live::new`, `AppState::reload`, `reload_from_file` (`src/lib.rs`); startup in `src/main.rs`.

## Requirements

- `src/config.rs`: `Credential { name, repos, clients, username, token_file }` under
  `Git::credential`, with the load errors listed in Design, "Config".
- `src/git/credential.rs`: `GitToken`, `Credentials::load`, `CredentialError`. Share the
  file checks with `key.rs` rather than copying them.
- `src/lib.rs`: `Live::new(config, key, credentials)`; `reload_from_file` loads them with
  the key, all or nothing; `Live::credentials()`.
- `src/main.rs`: startup fails closed on a `CredentialError`.
- Out of scope: using the tokens (T3), redaction beyond the D39 path (T2).

## Acceptance Criteria

- [x] Unit tests for every load error in Design, "Config", and for a valid config with two
      credentials in file order.
- [x] Unit tests for the file: mode `0644` refused, empty refused, two lines refused, one
      trailing newline accepted, a control character refused; no error text holds the
      file's content.
- [x] `tests/reload.rs`: a reload with a changed token file takes the new token; one with
      an unreadable token file keeps the old config and logs `reload failed`.
- [x] A config without `[[git.credential]]` loads exactly as before.
- [x] Standard gates pass.

## Implementation notes

- `src/key.rs`: the file and text checks are shared, not copied: `read_private_file`
  (mode, then read; `FileProblem`) and `secret_from_raw` (trim, empty, line break,
  printable ASCII; `RawProblem`, raw text zeroed). `UpstreamKey` uses both; a key with an
  inner line break still reports `NotHeaderSafe`, as before.
- `src/config.rs`: `Credential` under `Git::credential` (`#[serde(default)]`),
  `DEFAULT_GIT_USERNAME = "x-access-token"`, `Config::validate_credentials` after the
  clients. Names are letters, digits, `-`, `_`, `.`; a client listed twice in `clients`
  is refused. Tests: `credentials_load_in_file_order_with_defaults`, `credential_errors`,
  `a_credential_name_is_used_once`, `a_credential_client_needs_git_rights`,
  `a_token_as_token_file_is_refused_without_showing_it` (with an `sk-` value until #50
  adds the hosts' prefixes), `a_config_without_credentials_has_none`.
- `src/git/credential.rs`: `GitToken`, `Credentials::load`, `CredentialError` (names the
  credential and the path only), `len`, `is_empty`, `names`. `Held`'s `repos`, `clients`,
  `username` and `token` are unused until #51 (`#[allow(dead_code)]`, to be removed there).
- `Live::new`, `AppState::new` and `AppState::reload` take `Credentials` as a third
  argument; `Reloaded::credentials`; `credentials` count on `valet listening` and
  `config reloaded`. `tests/common::test_credentials` loads them for test valets.
- "A reload takes the new token" is a unit test in `src/git/credential.rs`
  (`a_reload_takes_the_new_token`), where the token can be looked at; `tests/reload.rs`
  (`a_reload_rereads_token_files_all_or_nothing`) covers the refusals and that the
  running credential stays.
- `CHANGELOG.md` and architecture § 2a's reload paragraph updated.