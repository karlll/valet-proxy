---
id: "bf21d113-78e8-414b-a462-3f86fb669ec1"
number: 28
title: "M3: launchd and systemd unit files"
createdAt: "2026-12-05T09:56:56.884863Z"
updatedAt: "2026-12-05T09:56:56.884863Z"
assignees: []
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

- [ ] `tests/packaging.rs` passes.
- [ ] The systemd unit passes `systemd-analyze verify`, run in an Ubuntu container (plan choice 6); the command and its output go in the implementation notes.
- [ ] Hand check by Karl: the launchd agent installed by the README's steps starts at
  login (or `launchctl bootstrap`), serves a call, reloads on `launchctl kill SIGHUP`.
- [ ] Standard gates pass.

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