//! The desktop window runs under a strict content security policy (security
//! row P12). With no policy, any script that got into the page could call
//! every native command; with this one, only the app's own bundled scripts
//! and styles load.

use serde_json::Value;

fn conf() -> Value {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The policy's directives as (name, sources).
fn directives(csp: &str) -> Vec<(String, Vec<String>)> {
    csp.split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| {
            let mut parts = d.split_whitespace().map(str::to_string);
            let name = parts.next().unwrap();
            (name, parts.collect())
        })
        .collect()
}

fn sources<'a>(dirs: &'a [(String, Vec<String>)], name: &str) -> &'a [String] {
    &dirs.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name} directive")).1
}

#[test]
fn release_policy_is_set() {
    assert!(conf()["app"]["security"]["csp"].is_string(), "app.security.csp must be a policy, not null");
}

#[test]
fn only_the_apps_own_scripts_and_styles_load() {
    let csp = conf()["app"]["security"]["csp"].as_str().unwrap().to_string();
    let dirs = directives(&csp);
    assert_eq!(sources(&dirs, "default-src"), ["'self'"]);
    assert_eq!(sources(&dirs, "script-src"), ["'self'"]);
    assert_eq!(sources(&dirs, "style-src"), ["'self'"]);
    assert_eq!(sources(&dirs, "object-src"), ["'none'"]);
    assert_eq!(sources(&dirs, "base-uri"), ["'none'"]);
    for (name, srcs) in &dirs {
        for s in srcs {
            assert!(
                !s.contains("unsafe") && !s.starts_with("http") || s == "http://ipc.localhost",
                "{name} allows {s}"
            );
        }
    }
}

#[test]
fn page_reaches_nothing_off_the_machine() {
    let csp = conf()["app"]["security"]["csp"].as_str().unwrap().to_string();
    let dirs = directives(&csp);
    for s in sources(&dirs, "connect-src") {
        assert!(["ipc:", "http://ipc.localhost"].contains(&s.as_str()), "connect-src allows {s}");
    }
}
