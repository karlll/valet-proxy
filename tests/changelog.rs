//! `CHANGELOG.md` agrees with `Cargo.toml` (D40): a version changed outside
//! `cargo release` has no changelog section, and this test fails.

const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// The released versions, newest first, from headings `## [x.y.z] - date`.
fn released() -> Vec<(&'static str, usize)> {
    CHANGELOG
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let rest = line.strip_prefix("## [")?;
            let (version, _) = rest.split_once(']')?;
            (version != "Unreleased").then_some((version, i))
        })
        .collect()
}

#[test]
fn changelog_has_an_unreleased_section() {
    assert!(
        CHANGELOG.lines().any(|l| l == "## [Unreleased]"),
        "CHANGELOG.md needs a `## [Unreleased]` heading"
    );
}

#[test]
fn newest_release_in_changelog_is_the_crate_version() {
    let Some(&(newest, line)) = released().first() else {
        // Nothing released yet: any version in Cargo.toml is fine.
        return;
    };
    assert_eq!(
        newest,
        env!("CARGO_PKG_VERSION"),
        "the newest `## [x.y.z]` in CHANGELOG.md is not Cargo.toml's version; \
         release with `cargo release`, which writes both"
    );
    let body: Vec<&str> = CHANGELOG
        .lines()
        .skip(line + 1)
        .take_while(|l| !l.starts_with("## ") && !l.starts_with('['))
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert!(
        !body.is_empty(),
        "the CHANGELOG.md section for {newest} is empty"
    );
}
