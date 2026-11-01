//! No native command takes a file or folder path from the webview (security
//! row J5). A command that needs a file opens the dialog itself, so a script
//! that got into the page cannot name a file to read, import or delete.
//!
//! This reads the command sources and fails on any `#[tauri::command]`
//! parameter that looks like a path: a word of its name is `path`, `dir`,
//! `file`, `folder` or `dest`, or its type is a `Path`.

const SOURCES: [(&str, &str); 2] = [
    ("commands.rs", include_str!("../src/commands.rs")),
    ("mobile.rs", include_str!("../src/mobile.rs")),
];

/// Commands allowed one path-like parameter, and why that is safe.
const ALLOWED: [(&str, &str, &str); 1] = [(
    "resolve_conflict",
    "conflict_path",
    "GleanStore::resolve_conflict refuses any path that is not a conflict file glean found in its own folder",
)];

/// (command name, [(parameter name, type)]) for every command in `src`.
fn commands(src: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = rest.find("#[tauri::command]") {
        rest = &rest[at + "#[tauri::command]".len()..];
        let fn_at = rest.find("fn ").expect("a command attribute without a fn");
        let sig = &rest[fn_at + 3..];
        let name: String = sig.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let open = sig.find('(').unwrap();
        // The parameter list ends at the matching close paren.
        let mut depth = 0;
        let mut close = open;
        for (i, c) in sig[open..].char_indices() {
            match c {
                '(' | '<' => depth += 1,
                ')' | '>' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let mut params = Vec::new();
        let mut depth = 0;
        let mut cur = String::new();
        for c in sig[open + 1..close].chars().chain(std::iter::once(',')) {
            match c {
                '<' | '(' => depth += 1,
                '>' | ')' => depth -= 1,
                _ => {}
            }
            if c == ',' && depth == 0 {
                if let Some((n, t)) = cur.split_once(':') {
                    params.push((n.trim().trim_start_matches("mut ").to_string(), t.trim().to_string()));
                }
                cur.clear();
            } else {
                cur.push(c);
            }
        }
        out.push((name, params));
    }
    out
}

fn looks_like_a_path(name: &str, ty: &str) -> bool {
    name.split('_').any(|w| ["path", "dir", "file", "folder", "dest"].contains(&w)) || ty.contains("Path")
}

#[test]
fn no_command_takes_a_path_from_the_page() {
    let mut bad = Vec::new();
    for (file, src) in SOURCES {
        for (cmd, params) in commands(src) {
            for (name, ty) in params {
                let allowed = ALLOWED.iter().any(|(c, p, _)| *c == cmd && *p == name);
                if looks_like_a_path(&name, &ty) && !allowed {
                    bad.push(format!("{file}: {cmd}({name}: {ty})"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "commands that take a path from the webview:\n{}", bad.join("\n"));
}

#[test]
fn the_scan_sees_the_commands() {
    let all: Vec<String> = SOURCES.iter().flat_map(|(_, s)| commands(s)).map(|(n, _)| n).collect();
    for cmd in ["init_store", "import_preview", "import_amazon_orders", "import_folder_preview", "resolve_conflict"] {
        assert!(all.iter().any(|n| n == cmd), "{cmd} is not a command any more; update this test");
    }
    assert!(all.len() > 50, "found only {} commands", all.len());
}

#[test]
fn the_parser_reads_parameters() {
    let src = "#[tauri::command]\npub async fn f(app: tauri::AppHandle, file_path: String, m: Option<u32>, state: State<'_, AppState>) -> R<()> {}";
    let cmds = commands(src);
    assert_eq!(cmds[0].0, "f");
    let names: Vec<&str> = cmds[0].1.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["app", "file_path", "m", "state"]);
}
