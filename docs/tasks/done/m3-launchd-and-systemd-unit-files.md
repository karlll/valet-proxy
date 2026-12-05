---
id: "bf21d113-78e8-414b-a462-3f86fb669ec1"
number: 28
title: "M3: launchd and systemd unit files"
createdAt: "2026-12-05T09:56:56.884863Z"
updatedAt: "2026-12-05T10:23:10.022560Z"
assignees:
- "Claude Code"
categories:
- "m3"
- "packaging"
priority: "medium"
order: 4
---

## Overview

Ship a launchd user agent and a systemd user unit, with README steps to install,
reload, stop and remove them (D37, plan choices 5 and 6).

## Context

Plan: docs/plans/m3.md, section T4. Depends on #27 (SIGHUP reload, which the units' reload commands use).
Decision D37: unit files in the repo plus README steps, no installer command. Plan choice 5: launchd user agent labelled `local.valet`, systemd user unit; both run `valet --config <path>` with the key from `key_file`. Plan choice 6: there is no Linux host, so the systemd unit is checked with `systemd-analyze verify` in an Ubuntu container (Docker Desktop is installed; `ubuntu:24.04` is pulled), not demonstrated. The README's existing "Run" section is `### 5. Run` under "Quick start".
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `packaging/launchd/local.valet.plist` and `packaging/systemd/valet.service`, as in
  "Examples"; paths the user replaces are marked.
- `README.md`: "Run as a service": install, start, check the log, reload
  (`launchctl kill SIGHUP …`, `systemctl --user reload valet`), stop and remove; the key
  from `key_file`.
- `tests/packaging.rs`: the plist passes `plutil -lint` (macOS only); both files run
  `valet --config`; the systemd unit has `ExecReload` sending SIGHUP.
- Out of scope: an installer command (D37); system-wide (root) units.

## Acceptance Criteria

- [x] `tests/packaging.rs` passes.
- [x] The systemd unit passes `systemd-analyze verify`, run in an Ubuntu container (plan choice 6); the command and its output go in the implementation notes.
- [x] Hand check by Karl: the launchd agent installed by the README's steps starts at
  login (or `launchctl bootstrap`), serves a call, reloads on `launchctl kill SIGHUP`.
- [x] Standard gates pass.

## Examples

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>local.valet</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Users/YOU/.cargo/bin/valet</string>
    <string>--config</string><string>/Users/YOU/.config/valet/valet.toml</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>/Users/YOU/Library/Logs/valet.log</string>
</dict>
</plist>
```

```ini
[Unit]
Description=valet: OpenRouter proxy that keeps the key from agents

[Service]
ExecStart=%h/.cargo/bin/valet --config %h/.config/valet/valet.toml
ExecReload=/bin/kill -HUP $MAINPID
Restart=on-failure

[Install]
WantedBy=default.target
```

## Implementation notes

- `packaging/launchd/local.valet.plist`: as in Examples, with a comment saying to replace `YOU` and to use `key_file`. `packaging/systemd/valet.service`: as in Examples, with the same comment.
- `tests/packaging.rs`: `plist_passes_plutil_lint` (macOS), `plist_runs_valet_with_a_config`, `systemd_unit_runs_valet_with_a_config`, `systemd_unit_reloads_with_sighup`, `systemd_unit_is_a_user_unit`.
- README: new "Run as a service" (cargo install, key_file, launchd and systemd: install, check, reload, restart, stop and remove; `KeepAlive` means bootout not kill; linger), a pointer from quick start step 5, and a troubleshooting row for a service that does not start. The README's `sed "s|/Users/YOU|$HOME|g"` output passes `plutil -lint`.
- `systemd-analyze verify` (plan choice 6), in `ubuntu:24.04` with `apt-get install systemd` (systemd 255.4-1ubuntu8.19), a stub executable at `/root/.cargo/bin/valet`, `XDG_RUNTIME_DIR=/run/user/0`:

  ```
  $ systemd-analyze verify --user /units/valet.service
  Failed to connect to system bus: No such file or directory
  exit=0
  ```
  The bus line is the container having no systemd running; there are no warnings about the unit. Negative controls: with the binary removed it fails (`Command /root/.cargo/bin/valet is not executable`, exit 1); a misspelled `ExecRelaod` is reported (`Unknown key name 'ExecRelaod'`) but exits 0, so the clean output above is what counts, and `systemd_unit_reloads_with_sighup` guards that directive.
- Hand check, 2026-12-05, accepted by Karl: installed by the README steps (`sed` + `launchctl bootstrap`); `launchctl print` showed running, never exited; `launchctl kill SIGHUP` logged `config reloaded` with the pid unchanged (63193); `/v1/models` 200 and a streamed chat call 200 with the new token, client named in the log. Login restart and remove (steps 7–8) not run.