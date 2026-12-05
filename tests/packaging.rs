//! The service unit files in `packaging/` (M3 T4, D37).

use std::path::PathBuf;

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

const PLIST: &str = "packaging/launchd/local.valet.plist";
const UNIT: &str = "packaging/systemd/valet.service";

/// The plist is one launchd accepts (macOS only: `plutil` ships with it).
#[cfg(target_os = "macos")]
#[test]
fn plist_passes_plutil_lint() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(PLIST);
    let out = std::process::Command::new("plutil")
        .arg("-lint")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Label `local.valet` (plan choice 5); runs `valet --config <path>`; logs to a file.
#[test]
fn plist_runs_valet_with_a_config() {
    let plist = read(PLIST);
    assert!(
        plist.contains("<key>Label</key><string>local.valet</string>"),
        "{plist}"
    );
    let args = plist
        .split("<key>ProgramArguments</key>")
        .nth(1)
        .and_then(|rest| rest.split("</array>").next())
        .expect("ProgramArguments array");
    let strings: Vec<&str> = args
        .split("<string>")
        .skip(1)
        .map(|s| s.split("</string>").next().unwrap())
        .collect();
    assert_eq!(strings.len(), 3, "{strings:?}");
    assert!(strings[0].ends_with("/valet"), "{strings:?}");
    assert_eq!(strings[1], "--config");
    assert!(strings[2].ends_with(".toml"), "{strings:?}");
    assert!(plist.contains("<key>StandardErrorPath</key>"), "{plist}");
}

/// The unit's directive lines, comments left out.
fn unit_lines() -> Vec<String> {
    read(UNIT)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

fn directive(name: &str) -> String {
    let lines = unit_lines();
    let prefix = format!("{name}=");
    let found: Vec<&String> = lines.iter().filter(|l| l.starts_with(&prefix)).collect();
    assert_eq!(found.len(), 1, "{name} in {lines:?}");
    found[0][prefix.len()..].to_string()
}

#[test]
fn systemd_unit_runs_valet_with_a_config() {
    let exec: Vec<String> = directive("ExecStart")
        .split_whitespace()
        .map(String::from)
        .collect();
    assert_eq!(exec.len(), 3, "{exec:?}");
    assert!(exec[0].ends_with("/valet"), "{exec:?}");
    assert_eq!(exec[1], "--config");
    assert!(exec[2].ends_with(".toml"), "{exec:?}");
}

/// `systemctl --user reload valet` sends SIGHUP, which reloads the config (D36).
#[test]
fn systemd_unit_reloads_with_sighup() {
    assert_eq!(directive("ExecReload"), "/bin/kill -HUP $MAINPID");
}

/// A user unit (plan choice 5): started with the user's session, not at boot as root.
#[test]
fn systemd_unit_is_a_user_unit() {
    assert_eq!(directive("WantedBy"), "default.target");
    assert!(!unit_lines().iter().any(|l| l.starts_with("User=")));
}
