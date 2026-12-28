//! Proxy tokens (D23): `valet_` followed by 64 lowercase hex characters from 32 random
//! bytes. The config stores only the SHA-256 of the whole token string.

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::{Client, Config};

/// Prefix of every token valet generates; it makes a leaked token recognisable.
pub const PREFIX: &str = "valet_";

/// A new random token, from the operating system's random source.
pub fn generate() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the OS random source is available");
    let mut token = String::with_capacity(PREFIX.len() + 64);
    token.push_str(PREFIX);
    push_hex(&mut token, &bytes);
    token
}

/// The lowercase hex SHA-256 of `token`, as `token_sha256` stores it. Authentication
/// uses this too, so the two cannot drift apart.
pub fn sha256_hex(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut hex = String::with_capacity(64);
    push_hex(&mut hex, &digest);
    hex
}

/// The client whose `token_sha256` is the hash of `token`, or `None`. The token is
/// hashed first, so comparison time does not depend on how much of a guessed token is
/// right; the hash is compared against every client in constant time, without stopping
/// at a match. `/v1` (`Authorization: Bearer`) and `/git/` (`X-Valet-Token`, D46) both
/// use it.
pub fn find_client<'c>(token: &str, config: &'c Config) -> Option<&'c Client> {
    if token.is_empty() {
        return None;
    }
    let hex = sha256_hex(token);
    let mut found = None;
    for client in &config.client {
        if bool::from(hex.as_bytes().ct_eq(client.token_sha256.as_bytes())) {
            found = Some(client);
        }
    }
    found
}

fn push_hex(out: &mut String, bytes: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
}

/// The `[[client]]` block for a token, ready to paste into `valet.toml`. The name is
/// written as a TOML string, so any name is safe. `models` is required (D34): the block
/// allows every model and says how to narrow it; `origins` is left at its default,
/// local programs only, with a comment for browser clients. `models` says it needs
/// `[upstream]`; `git_read` and `git_push` are comments, since they need `[git]` (D41).
pub fn client_block(name: &str, token: &str) -> String {
    let quoted = toml::Value::String(name.to_owned()).to_string();
    format!(
        "[[client]]\nname = {quoted}\ntoken_sha256 = \"{}\"\n\
         models = [\"*\"]                 # needs [upstream]; narrow it: e.g. [\"anthropic/claude-haiku-*\"]\n\
         # origins = [\"https://…\"]      # for a browser client; also in [cors].origins\n\
         # git_read = [\"github.com/you/*\"]    # repositories it may clone; needs [git]\n\
         # git_push = [\"github.com/you/repo\"] # repositories it may push to, and read\n",
        sha256_hex(token)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_tokens_have_the_d23_form() {
        let t = generate();
        let hex = t.strip_prefix("valet_").expect("prefix");
        assert_eq!(hex.len(), 64, "{t}");
        assert!(
            hex.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "{t}"
        );
    }

    #[test]
    fn two_tokens_differ() {
        assert_ne!(generate(), generate());
    }

    #[test]
    fn sha256_hex_of_test() {
        assert_eq!(
            sha256_hex("test"),
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );
    }

    #[test]
    fn the_block_quotes_any_name() {
        for name in [
            "waos",
            "my \"agent\"",
            "a\\b",
            "line\nbreak",
            "ö ü",
            "'single'",
        ] {
            let block = client_block(name, "valet_x");
            let value: toml::Table = toml::from_str(&block).expect(&block);
            let client = &value["client"].as_array().unwrap()[0];
            assert_eq!(client["name"].as_str(), Some(name), "{block}");
            assert_eq!(
                client["token_sha256"].as_str(),
                Some(sha256_hex("valet_x").as_str())
            );
        }
    }
}
