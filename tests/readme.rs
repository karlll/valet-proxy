//! Every config in the README loads (M5 T10).
//!
//! A ```toml block is either a whole config or a part of one, such as a `[log]` table or a
//! few `[[client]]`s. Each is laid over [`BASE`]: a table or array of tables in the block
//! replaces the base's. A `token_sha256 = "…"` placeholder becomes a real hash. The result
//! must parse and pass validation, as `valet` would load it.

use valet_proxy::config;

/// Both services, and the origins the README's examples use.
const BASE: &str = r#"
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "OPENROUTER_API_KEY"

[git]
hosts = ["github.com"]

[cors]
origins = ["https://waos.computer", "http://localhost:5173"]

[[client]]
name = "base"
token_sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
models = ["*"]
"#;

fn toml_blocks(markdown: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (n, line) in markdown.lines().enumerate() {
        match &mut current {
            None if line.trim_start() == "```toml" => current = Some((n + 1, String::new())),
            None => {}
            Some(_) if line.trim_start() == "```" => blocks.push(current.take().unwrap()),
            Some((_, text)) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    assert!(current.is_none(), "an unclosed ```toml block");
    blocks
}

/// `block` over [`BASE`]; distinct placeholder hashes, so client tokens stay unique.
fn with_base(block: &str) -> String {
    let mut n = 0;
    let block = block
        .split("\"…\"")
        .enumerate()
        .map(|(i, part)| {
            if i == 0 {
                part.to_owned()
            } else {
                n += 1;
                format!("\"{:064x}\"{part}", n)
            }
        })
        .collect::<String>();
    let mut base: toml::Table = toml::from_str(BASE).unwrap();
    let over: toml::Table = toml::from_str(&block).unwrap_or_else(|e| panic!("{e}\n{block}"));
    for (key, value) in over {
        base.insert(key, value);
    }
    toml::to_string(&base).unwrap()
}

#[test]
fn every_toml_block_in_the_readme_loads() {
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    let blocks = toml_blocks(&readme);
    assert!(blocks.len() >= 5, "found only {} blocks", blocks.len());
    for (line, block) in blocks {
        let text = with_base(&block);
        let mut c = config::parse(&text)
            .unwrap_or_else(|e| panic!("README.md:{line}: {e}\n--- as loaded:\n{text}"));
        c.validate()
            .unwrap_or_else(|e| panic!("README.md:{line}: {e}\n--- as loaded:\n{text}"));
    }
}

/// The base alone loads, so a failure above is the block's.
#[test]
fn the_base_loads() {
    let mut c = config::parse(BASE).unwrap();
    c.validate().unwrap();
}
