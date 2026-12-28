---
id: "348d4947-837a-43e5-9ec3-612625353095"
number: 49
title: "M6: Config and loading of git credentials"
createdAt: "2026-12-28T19:58:23.187666Z"
updatedAt: "2026-12-28T19:58:32.244103Z"
assignees: []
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

- [ ] Unit tests for every load error in Design, "Config", and for a valid config with two
      credentials in file order.
- [ ] Unit tests for the file: mode `0644` refused, empty refused, two lines refused, one
      trailing newline accepted, a control character refused; no error text holds the
      file's content.
- [ ] `tests/reload.rs`: a reload with a changed token file takes the new token; one with
      an unreadable token file keeps the old config and logs `reload failed`.
- [ ] A config without `[[git.credential]]` loads exactly as before.
- [ ] Standard gates pass.