//! `docs/openapi.json` (#34) agrees with the code: its paths and methods are `ROUTES`,
//! and its error codes are exactly the ones `ApiError` can return.

use std::collections::BTreeSet;

use serde_json::Value;
use valet_proxy::ROUTES;
use valet_proxy::error::ApiError;
use valet_proxy::policy::{Extra, Refusal};

const SPEC: &str = include_str!("../docs/openapi.json");
const ERROR_RS: &str = include_str!("../src/error.rs");

fn spec() -> Value {
    serde_json::from_str(SPEC).expect("docs/openapi.json is JSON")
}

/// One of every `ApiError` constructor. `every_constructor_is_listed` keeps it complete.
fn every_error() -> Vec<ApiError> {
    vec![
        ApiError::misdirected_host("127.0.0.1:8080"),
        ApiError::origin_not_allowed(),
        ApiError::client_origin_not_allowed(),
        ApiError::model_not_allowed("x/y"),
        ApiError::model_required(),
        ApiError::extra_not_allowed("plugins", None),
        ApiError::invalid_request("bad"),
        ApiError::invalid_api_key(),
        ApiError::not_found(),
        ApiError::invalid_json(),
        ApiError::unreadable_body(),
        ApiError::body_too_large(),
        ApiError::upstream_unreachable(),
        ApiError::rate_limited(1),
        ApiError::upstream_invalid_response(),
        ApiError::upstream_timeout(),
    ]
}

/// Every `{status, code}` pair the spec documents: a response under an operation, or in
/// `components.responses` keyed by the status the operations use it for.
fn spec_pairs(spec: &Value) -> BTreeSet<(u16, String)> {
    let responses = &spec["components"]["responses"];
    let codes_of = |r: &Value| -> Vec<String> {
        r["content"]["application/json"]["x-valet-codes"]
            .as_array()
            .map(|a| a.iter().map(|c| c.as_str().unwrap().to_string()).collect())
            .unwrap_or_default()
    };
    let resolve = |r: &Value| -> Value {
        match r["$ref"].as_str() {
            Some(path) => {
                let name = path
                    .strip_prefix("#/components/responses/")
                    .unwrap_or_else(|| panic!("unexpected $ref {path}"));
                responses[name].clone()
            }
            None => r.clone(),
        }
    };

    let mut pairs = BTreeSet::new();
    for item in spec["paths"].as_object().unwrap().values() {
        for op in item.as_object().unwrap().values() {
            for (status, r) in op["responses"].as_object().unwrap() {
                let Ok(status) = status.parse::<u16>() else {
                    continue; // `default`: OpenRouter's answer
                };
                for code in codes_of(&resolve(r)) {
                    pairs.insert((status, code));
                }
            }
        }
    }
    // 404 is for paths and methods the spec does not list, so no operation names it.
    for code in codes_of(&responses["NotFound"]) {
        pairs.insert((404, code));
    }
    pairs
}

#[test]
fn paths_and_methods_are_the_routes() {
    let spec = spec();
    let base = spec["servers"][0]["url"].as_str().unwrap();
    let prefix = url::Url::parse(base).unwrap().path().to_string();

    let mut documented = BTreeSet::new();
    for (path, item) in spec["paths"].as_object().unwrap() {
        for method in item.as_object().unwrap().keys() {
            documented.insert((format!("{prefix}{path}"), method.to_uppercase()));
        }
    }
    let served: BTreeSet<_> = ROUTES
        .iter()
        .map(|(p, m)| (p.to_string(), m.as_str().to_string()))
        .collect();
    assert_eq!(documented, served);
}

#[test]
fn error_codes_are_the_ones_valet_returns() {
    let documented = spec_pairs(&spec());
    let returned: BTreeSet<_> = every_error()
        .iter()
        .map(|e| (e.status.as_u16(), e.code.to_string()))
        .collect();
    assert_eq!(documented, returned);
}

#[test]
fn error_types_are_the_ones_valet_returns() {
    let spec = spec();
    let documented: BTreeSet<&str> = spec["components"]["schemas"]["Error"]["properties"]["error"]
        ["properties"]["type"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    let returned: BTreeSet<&str> = every_error().iter().map(|e| e.kind).collect();
    assert_eq!(documented, returned);
}

/// A constructor added to `src/error.rs` must be added to `every_error`, so the two tests
/// above see its code.
#[test]
fn every_constructor_is_listed() {
    let constructors = ERROR_RS
        .split("impl ApiError {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("src/error.rs has an `impl ApiError` block")
        .lines()
        .filter(|l| l.trim_start().starts_with("pub fn "))
        .count();
    assert_eq!(
        constructors,
        every_error().len(),
        "list every `ApiError` constructor in `every_error`"
    );
}

/// The policy refusals map onto constructors already listed.
#[test]
fn policy_refusals_are_covered() {
    let listed: BTreeSet<_> = every_error().iter().map(|e| e.code).collect();
    let refusals = [
        Refusal::NoModel,
        Refusal::Model("x/y".into()),
        Refusal::Extra(Extra {
            what: "plugins".into(),
            allow_with: None,
        }),
        Refusal::Shape("bad"),
    ];
    for r in &refusals {
        assert!(listed.contains(ApiError::from(r).code));
    }
}
