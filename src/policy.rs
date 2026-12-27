//! What a client may ask for (F13, D1, D27–D29, D33, D34): the model allowlist and the
//! paid extras, checked on every chat and Responses body before it goes upstream, and
//! (from T4) used to filter `/v1/models`.
//!
//! A [`Policy`] is built once per client at startup. [`Policy::check_body`] reads the
//! parsed body only; the bytes that go upstream are the bytes the client sent.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::config::Client;

/// Model suffixes that cost nothing extra and are always allowed (D28).
const FREE_SUFFIXES: &[&str] = &["free", "floor", "exacto"];

/// Tool types that are web search, allowed with `web_search` (D28, D29).
const WEB_SEARCH_TOOLS: &[&str] = &["openrouter:web_search", "web_search", "web_search_preview"];

/// The longest piece of a request body echoed in an error or a log line.
const MAX_ECHO: usize = 120;

/// One `models` entry (D27), or the path of a `git_read` or `git_push` entry (D44,
/// `git::rights`): an exact id in which `*` matches any run of characters,
/// `/` included. Matched against the id without its `:suffix` part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    /// The entry split at `*`: one piece means an exact id.
    pieces: Vec<String>,
}

impl Pattern {
    pub fn new(entry: &str) -> Pattern {
        Pattern {
            pieces: entry.split('*').map(str::to_owned).collect(),
        }
    }

    /// Whether `id` starts with the first piece, ends with the last, and contains the
    /// middle pieces in order, without overlap.
    pub fn matches(&self, id: &str) -> bool {
        let (first, rest) = self.pieces.split_first().expect("split yields a piece");
        let Some((last, middle)) = rest.split_last() else {
            return id == first;
        };
        if id.len() < first.len() + last.len() || !id.starts_with(first.as_str()) {
            return false;
        }
        if !id.ends_with(last.as_str()) {
            return false;
        }
        let mut inner = &id[first.len()..id.len() - last.len()];
        for piece in middle {
            match inner.find(piece.as_str()) {
                Some(at) => inner = &inner[at + piece.len()..],
                None => return false,
            }
        }
        true
    }
}

/// Why a body was refused. Each maps to one error in [`crate::error::ApiError`]
/// (plan choice 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// No `model`, or an empty one: OpenRouter would use the account's default (D34).
    NoModel,
    /// A model id (as requested, suffixes included) outside the allowlist.
    Model(String),
    /// A paid extra the client's `extras` does not allow.
    Extra(Extra),
    /// `model`, `models`, `plugins` or `tools` of the wrong JSON shape; the message.
    Shape(&'static str),
}

/// A refused extra: what it was, and the `extras` entry that would allow it, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extra {
    /// For people: "the model suffix :online", "the plugin pdf", …
    pub what: String,
    /// The entry to add to `extras`, such as `web_search` or `tool:code_interpreter`;
    /// `None` when nothing allows it (an unknown suffix, a tool without a type).
    pub allow_with: Option<String>,
}

impl Refusal {
    /// The refused name for the log: a model id, an `extras` entry, or the extra itself.
    pub fn name(&self) -> String {
        match self {
            Refusal::NoModel => "-".into(),
            Refusal::Model(id) => id.clone(),
            Refusal::Extra(e) => e.allow_with.clone().unwrap_or_else(|| e.what.clone()),
            Refusal::Shape(_) => "-".into(),
        }
    }
}

/// A client's parsed allowlist, built once at startup.
#[derive(Debug, Clone)]
pub struct Policy {
    models: Vec<Pattern>,
    web_search: bool,
    nitro: bool,
    plugins: HashSet<String>,
    tools: HashSet<String>,
}

impl Policy {
    /// `c` must have passed config validation.
    pub fn from_client(c: &Client) -> Policy {
        let mut p = Policy {
            models: c.model_patterns().iter().map(|m| Pattern::new(m)).collect(),
            web_search: false,
            nitro: false,
            plugins: HashSet::new(),
            tools: HashSet::new(),
        };
        for e in &c.extras {
            match e.as_str() {
                "web_search" => p.web_search = true,
                "nitro" => p.nitro = true,
                _ => {
                    if let Some(id) = e.strip_prefix("plugin:") {
                        p.plugins.insert(id.to_owned());
                    } else if let Some(t) = e.strip_prefix("tool:") {
                        p.tools.insert(t.to_owned());
                    }
                }
            }
        }
        p
    }

    /// May this client call `id`, suffixes included? The part before the first `:`
    /// must match a pattern (D27); each suffix follows D28.
    pub fn model_allowed(&self, id: &str) -> Result<(), Refusal> {
        let mut parts = id.split(':');
        let base = parts.next().unwrap_or_default();
        if !self.models.iter().any(|p| p.matches(base)) {
            return Err(Refusal::Model(clip(id)));
        }
        for suffix in parts {
            let allowed = match suffix {
                s if FREE_SUFFIXES.contains(&s) => true,
                "online" => self.web_search,
                "nitro" => self.nitro,
                _ => false,
            };
            if !allowed {
                let allow_with = match suffix {
                    "online" => Some("web_search".to_owned()),
                    "nitro" => Some("nitro".to_owned()),
                    _ => None,
                };
                return Err(Refusal::Extra(Extra {
                    what: format!("the model suffix :{}", clip(suffix)),
                    allow_with,
                }));
            }
        }
        Ok(())
    }

    /// The body check for chat and Responses, in the plan's order: `model`, `models`,
    /// `plugins`, `web_search_options`, `tools`. Other fields pass (D33).
    pub fn check_body(&self, body: &Map<String, Value>) -> Result<(), Refusal> {
        // 1. model: required (D34).
        match body.get("model") {
            None | Some(Value::Null) => return Err(Refusal::NoModel),
            Some(Value::String(m)) if m.is_empty() => return Err(Refusal::NoModel),
            Some(Value::String(m)) => self.model_allowed(m)?,
            Some(_) => return Err(Refusal::Shape("`model` must be a string")),
        }

        // 2. models: the fallback list, each entry checked like `model` (D1).
        if let Some(models) = present(body, "models") {
            let Value::Array(models) = models else {
                return Err(Refusal::Shape("`models` must be an array of strings"));
            };
            for m in models {
                let Value::String(m) = m else {
                    return Err(Refusal::Shape("`models` must be an array of strings"));
                };
                self.model_allowed(m)?;
            }
        }

        // 3. plugins: `web` is web search; any other id needs `plugin:<id>`.
        if let Some(plugins) = present(body, "plugins") {
            const SHAPE: &str = "`plugins` must be an array of objects with a string `id`";
            let Value::Array(plugins) = plugins else {
                return Err(Refusal::Shape(SHAPE));
            };
            for plugin in plugins {
                let Some(Value::String(id)) = plugin.as_object().and_then(|p| p.get("id")) else {
                    return Err(Refusal::Shape(SHAPE));
                };
                if plugin.get("enabled") == Some(&Value::Bool(false)) {
                    continue;
                }
                if id == "web" {
                    self.need_web_search("the web plugin")?;
                } else if !self.plugins.contains(id) {
                    return Err(Refusal::Extra(Extra {
                        what: format!("the plugin {}", clip(id)),
                        allow_with: Some(format!("plugin:{}", clip(id))),
                    }));
                }
            }
        }

        // 4. web_search_options: present and not null is web search.
        if present(body, "web_search_options").is_some() {
            self.need_web_search("web_search_options")?;
        }

        // 5. tools: every type but `function` is a paid built-in (D29).
        if let Some(tools) = present(body, "tools") {
            let Value::Array(tools) = tools else {
                return Err(Refusal::Shape("`tools` must be an array of objects"));
            };
            for tool in tools {
                let Some(tool) = tool.as_object() else {
                    return Err(Refusal::Shape("`tools` must be an array of objects"));
                };
                match tool.get("type") {
                    Some(Value::String(t)) if t == "function" => {}
                    Some(Value::String(t)) if WEB_SEARCH_TOOLS.contains(&t.as_str()) => {
                        self.need_web_search(&format!("the tool type {t}"))?;
                    }
                    Some(Value::String(t)) if self.tools.contains(t) => {}
                    Some(Value::String(t)) => {
                        return Err(Refusal::Extra(Extra {
                            what: format!("the tool type {}", clip(t)),
                            allow_with: Some(format!("tool:{}", clip(t))),
                        }));
                    }
                    _ => {
                        return Err(Refusal::Extra(Extra {
                            what: "a tool without a string `type`".into(),
                            allow_with: None,
                        }));
                    }
                }
            }
        }
        Ok(())
    }

    fn need_web_search(&self, what: &str) -> Result<(), Refusal> {
        if self.web_search {
            return Ok(());
        }
        Err(Refusal::Extra(Extra {
            what: what.to_owned(),
            allow_with: Some("web_search".into()),
        }))
    }
}

/// `body[key]`, treating `null` as absent.
fn present<'b>(body: &'b Map<String, Value>, key: &str) -> Option<&'b Value> {
    body.get(key).filter(|v| !v.is_null())
}

/// At most [`MAX_ECHO`] characters of a value from the body, for errors and logs.
pub(crate) fn clip(s: &str) -> String {
    match s.char_indices().nth(MAX_ECHO) {
        Some((at, _)) => format!("{}…", &s[..at]),
        None => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn policy(models: &[&str], extras: &[&str]) -> Policy {
        Policy::from_client(&Client {
            name: "t".into(),
            token_sha256: String::new(),
            origins: vec![],
            models: Some(models.iter().map(|s| s.to_string()).collect()),
            extras: extras.iter().map(|s| s.to_string()).collect(),
            requests_per_minute: 60,
            git_read: vec![],
            git_push: vec![],
            git_requests_per_minute: 300,
        })
    }

    fn body(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn extra_needed(r: Result<(), Refusal>) -> Option<String> {
        match r {
            Err(Refusal::Extra(e)) => e.allow_with,
            other => panic!("expected an Extra refusal, got {other:?}"),
        }
    }

    #[test]
    fn star_matches_across_slashes() {
        let p = Pattern::new("*");
        assert!(p.matches("anthropic/claude-x"));
        assert!(p.matches("a/b/c"));
        assert!(p.matches(""));
    }

    #[test]
    fn prefix_patterns() {
        let p = Pattern::new("anthropic/*");
        assert!(p.matches("anthropic/claude-x"));
        assert!(!p.matches("openai/x"));
        assert!(!p.matches("anthropic"));
        assert!(Pattern::new("openai/gpt-*").matches("openai/gpt-5"));
        assert!(!Pattern::new("openai/gpt-*").matches("openai/o3"));
    }

    #[test]
    fn exact_pattern_matches_only_itself() {
        let p = Pattern::new("openai/gpt-5");
        assert!(p.matches("openai/gpt-5"));
        assert!(!p.matches("openai/gpt-5-mini"));
        assert!(!p.matches("xopenai/gpt-5"));
    }

    #[test]
    fn middle_and_suffix_stars() {
        let p = Pattern::new("*/claude-*-haiku*");
        assert!(p.matches("anthropic/claude-3.5-haiku"));
        assert!(p.matches("anthropic/claude-3-haiku-20240307"));
        assert!(!p.matches("anthropic/claude-3-sonnet"));
        // Pieces may not overlap: "ab*ba" needs at least "abba".
        assert!(!Pattern::new("ab*ba").matches("aba"));
        assert!(Pattern::new("ab*ba").matches("abba"));
        assert!(!Pattern::new("a*b*c").matches("acb"));
    }

    #[test]
    fn free_suffixes_are_allowed() {
        let p = policy(&["a/*"], &[]);
        for id in ["a/b:free", "a/b:floor", "a/b:exacto", "a/b:free:floor"] {
            assert_eq!(p.model_allowed(id), Ok(()), "{id}");
        }
    }

    #[test]
    fn suffixes_match_against_the_base_only() {
        let p = policy(&["a/b"], &[]);
        assert_eq!(p.model_allowed("a/b:free"), Ok(()));
        assert_eq!(
            p.model_allowed("a/c:free"),
            Err(Refusal::Model("a/c:free".into()))
        );
    }

    #[test]
    fn online_needs_web_search() {
        let p = policy(&["*"], &[]);
        assert_eq!(
            extra_needed(p.model_allowed("a/b:online")).as_deref(),
            Some("web_search")
        );
        assert_eq!(
            extra_needed(p.model_allowed("a/b:free:online")).as_deref(),
            Some("web_search")
        );
        let p = policy(&["*"], &["web_search"]);
        assert_eq!(p.model_allowed("a/b:online"), Ok(()));
        assert_eq!(p.model_allowed("a/b:free:online"), Ok(()));
    }

    #[test]
    fn nitro_needs_nitro() {
        let p = policy(&["*"], &["web_search"]);
        assert_eq!(
            extra_needed(p.model_allowed("a/b:nitro")).as_deref(),
            Some("nitro")
        );
        assert_eq!(
            policy(&["*"], &["nitro"]).model_allowed("a/b:nitro"),
            Ok(())
        );
    }

    #[test]
    fn unknown_suffixes_are_refused() {
        let p = policy(&["*"], &["web_search", "nitro"]);
        assert_eq!(extra_needed(p.model_allowed("a/b:thinking")), None);
        assert_eq!(extra_needed(p.model_allowed("a/b:")), None);
    }

    #[test]
    fn model_is_required() {
        let p = policy(&["*"], &[]);
        assert_eq!(p.check_body(&body(json!({}))), Err(Refusal::NoModel));
        assert_eq!(
            p.check_body(&body(json!({"model": null}))),
            Err(Refusal::NoModel)
        );
        assert_eq!(
            p.check_body(&body(json!({"model": ""}))),
            Err(Refusal::NoModel)
        );
        assert!(matches!(
            p.check_body(&body(json!({"model": 5}))),
            Err(Refusal::Shape(_))
        ));
    }

    #[test]
    fn model_outside_the_allowlist() {
        let p = policy(&["anthropic/*"], &[]);
        assert_eq!(
            p.check_body(&body(json!({"model": "anthropic/claude-x"}))),
            Ok(())
        );
        assert_eq!(
            p.check_body(&body(json!({"model": "openai/gpt-5"}))),
            Err(Refusal::Model("openai/gpt-5".into()))
        );
    }

    #[test]
    fn every_entry_of_models_is_checked() {
        let p = policy(&["anthropic/*"], &[]);
        let ok = json!({"model": "anthropic/a", "models": ["anthropic/b", "anthropic/c"]});
        assert_eq!(p.check_body(&body(ok)), Ok(()));
        let hidden = json!({"model": "anthropic/a", "models": ["anthropic/b", "openai/x"]});
        assert_eq!(
            p.check_body(&body(hidden)),
            Err(Refusal::Model("openai/x".into()))
        );
        let online = json!({"model": "anthropic/a", "models": ["anthropic/b:online"]});
        assert_eq!(
            extra_needed(p.check_body(&body(online))).as_deref(),
            Some("web_search")
        );
        for bad in [json!("anthropic/b"), json!([1]), json!({})] {
            assert!(matches!(
                p.check_body(&body(json!({"model": "anthropic/a", "models": bad}))),
                Err(Refusal::Shape(_))
            ));
        }
        assert_eq!(
            p.check_body(&body(json!({"model": "anthropic/a", "models": null}))),
            Ok(())
        );
    }

    #[test]
    fn plugins() {
        let p = policy(&["*"], &["plugin:pdf"]);
        let with = |plugins: Value| body(json!({"model": "a/b", "plugins": plugins}));
        assert_eq!(
            extra_needed(p.check_body(&with(json!([{"id": "web"}])))).as_deref(),
            Some("web_search")
        );
        assert_eq!(p.check_body(&with(json!([{"id": "pdf"}]))), Ok(()));
        assert_eq!(
            extra_needed(p.check_body(&with(json!([{"id": "response-healing"}])))).as_deref(),
            Some("plugin:response-healing")
        );
        // Turned off: no cost, always allowed (D28).
        assert_eq!(
            p.check_body(&with(json!([{"id": "web", "enabled": false}]))),
            Ok(())
        );
        assert_eq!(
            extra_needed(p.check_body(&with(json!([{"id": "web", "enabled": true}])))).as_deref(),
            Some("web_search")
        );
        assert_eq!(p.check_body(&with(json!([]))), Ok(()));
        assert_eq!(p.check_body(&with(Value::Null)), Ok(()));
        for bad in [
            json!({"id": "web"}),
            json!(["web"]),
            json!([{}]),
            json!([{"id": 1}]),
        ] {
            assert!(matches!(p.check_body(&with(bad)), Err(Refusal::Shape(_))));
        }
        let ws = policy(&["*"], &["web_search"]);
        assert_eq!(ws.check_body(&with(json!([{"id": "web"}]))), Ok(()));
    }

    #[test]
    fn web_search_options() {
        let p = policy(&["*"], &[]);
        let with = |v: Value| body(json!({"model": "a/b", "web_search_options": v}));
        assert_eq!(p.check_body(&with(Value::Null)), Ok(()));
        assert_eq!(
            extra_needed(p.check_body(&with(json!({})))).as_deref(),
            Some("web_search")
        );
        assert_eq!(
            policy(&["*"], &["web_search"]).check_body(&with(json!({}))),
            Ok(())
        );
    }

    #[test]
    fn tools() {
        let p = policy(&["*"], &["tool:openrouter:datetime"]);
        let with = |tools: Value| body(json!({"model": "a/b", "tools": tools}));
        let function = json!({"type": "function", "function": {"name": "f"}});
        assert_eq!(p.check_body(&with(json!([function.clone()]))), Ok(()));
        assert_eq!(
            p.check_body(&with(json!([function, {"type": "openrouter:datetime"}]))),
            Ok(())
        );
        for t in WEB_SEARCH_TOOLS {
            assert_eq!(
                extra_needed(p.check_body(&with(json!([{"type": t}])))).as_deref(),
                Some("web_search"),
                "{t}"
            );
        }
        assert_eq!(
            extra_needed(p.check_body(&with(json!([{"type": "code_interpreter"}])))).as_deref(),
            Some("tool:code_interpreter")
        );
        // A tool with no type, or a non-string one, cannot be allowed.
        assert_eq!(
            extra_needed(p.check_body(&with(json!([{"name": "f"}])))),
            None
        );
        assert_eq!(
            extra_needed(p.check_body(&with(json!([{"type": 1}])))),
            None
        );
        for bad in [json!({"type": "function"}), json!(["function"])] {
            assert!(matches!(p.check_body(&with(bad)), Err(Refusal::Shape(_))));
        }
        let ws = policy(&["*"], &["web_search"]);
        assert_eq!(
            ws.check_body(&with(json!([{"type": "web_search_preview"}]))),
            Ok(())
        );
    }

    #[test]
    fn other_fields_pass() {
        let p = policy(&["*"], &[]);
        let b = json!({"model": "a/b", "provider": {"sort": "price"}, "reasoning": {}, "x": 1});
        assert_eq!(p.check_body(&body(b)), Ok(()));
    }

    #[test]
    fn echoed_values_are_clipped() {
        let p = policy(&["a/*"], &[]);
        let long = "x".repeat(1000);
        let Err(Refusal::Model(id)) = p.model_allowed(&long) else {
            panic!()
        };
        assert!(id.chars().count() <= MAX_ECHO + 1);
    }
}
