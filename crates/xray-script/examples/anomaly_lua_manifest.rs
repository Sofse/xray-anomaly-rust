#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use xray_script::ScriptEngine;
use xray_vfs::VirtualFileSystem;

#[derive(Debug)]
enum Token {
    Identifier(String),
    String(String),
    Symbol(char),
}

fn is_lua_keyword(identifier: &str) -> bool {
    matches!(
        identifier,
        "and"
            | "break"
            | "do"
            | "else"
            | "elseif"
            | "end"
            | "false"
            | "for"
            | "function"
            | "goto"
            | "if"
            | "in"
            | "local"
            | "nil"
            | "not"
            | "or"
            | "repeat"
            | "return"
            | "then"
            | "true"
            | "until"
            | "while"
    )
}

fn long_bracket_open(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    if bytes.get(start) != Some(&b'[') {
        return None;
    }
    let mut cursor = start + 1;
    while bytes.get(cursor) == Some(&b'=') {
        cursor += 1;
    }
    (bytes.get(cursor) == Some(&b'[')).then_some((cursor - start - 1, cursor + 1))
}

fn scan_long_bracket(bytes: &[u8], start: usize, equals: usize, body: usize) -> (String, usize) {
    let mut close = vec![b']'];
    close.extend(std::iter::repeat_n(b'=', equals));
    close.push(b']');
    let mut cursor = body;
    while cursor + close.len() <= bytes.len() {
        if bytes[cursor..cursor + close.len()] == close {
            return (
                String::from_utf8_lossy(&bytes[body..cursor]).into_owned(),
                cursor + close.len(),
            );
        }
        cursor += 1;
    }
    (
        String::from_utf8_lossy(&bytes[body..]).into_owned(),
        bytes.len().max(start),
    )
}

fn lex(bytes: &[u8]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut cursor = 0;
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        if byte.is_ascii_whitespace() {
            cursor += 1;
            continue;
        }
        if bytes.get(cursor..cursor + 2) == Some(b"--") {
            if let Some((equals, body)) = long_bracket_open(bytes, cursor + 2) {
                let (_, end) = scan_long_bracket(bytes, cursor + 2, equals, body);
                cursor = end;
            } else {
                while cursor < bytes.len() && bytes[cursor] != b'\n' {
                    cursor += 1;
                }
            }
            continue;
        }
        if let Some((equals, body)) = long_bracket_open(bytes, cursor) {
            let (value, end) = scan_long_bracket(bytes, cursor, equals, body);
            tokens.push(Token::String(value));
            cursor = end;
            continue;
        }
        if byte == b'\'' || byte == b'"' {
            let quote = byte;
            cursor += 1;
            let mut value = Vec::new();
            while cursor < bytes.len() {
                let current = bytes[cursor];
                cursor += 1;
                if current == quote {
                    break;
                }
                if current == b'\\' && cursor < bytes.len() {
                    let escaped = bytes[cursor];
                    cursor += 1;
                    match escaped {
                        b'n' => value.push(b'\n'),
                        b'r' => value.push(b'\r'),
                        b't' => value.push(b'\t'),
                        b'\\' | b'\'' | b'"' => value.push(escaped),
                        other => {
                            value.push(b'\\');
                            value.push(other);
                        }
                    }
                } else {
                    value.push(current);
                }
            }
            tokens.push(Token::String(String::from_utf8_lossy(&value).into_owned()));
            continue;
        }
        if byte == b'_' || byte.is_ascii_alphabetic() {
            let start = cursor;
            cursor += 1;
            while cursor < bytes.len()
                && (bytes[cursor] == b'_' || bytes[cursor].is_ascii_alphanumeric())
            {
                cursor += 1;
            }
            tokens.push(Token::Identifier(
                String::from_utf8_lossy(&bytes[start..cursor]).into_owned(),
            ));
            continue;
        }
        tokens.push(Token::Symbol(byte as char));
        cursor += 1;
    }
    tokens
}

fn json_string(value: &str) -> String {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if ch.is_control() => output.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => output.push(ch),
        }
    }
    output.push('"');
    output
}

fn json_array(values: &BTreeSet<String>) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| json_string(value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn json_string_array(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| json_string(value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

// Index potential Luabind definitions, including conditional builds. Literal
// matches are evidence of source locations, never evidence of runtime support.
fn cpp_classes(
    dir: &std::path::Path,
    base: &std::path::Path,
    index: &mut BTreeMap<String, BTreeSet<String>>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            cpp_classes(&path, base, index)?;
            continue;
        }
        if path.extension().is_none_or(|e| e != "cpp") {
            continue;
        }
        let bytes = fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        if !text.contains("script_register") && !text.contains("class_<") {
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            let Some((before, rest)) = code.split_once('"') else {
                continue;
            };
            if !before.contains("class_") && !before.contains("CLASS") {
                continue;
            }
            let Some((name, _)) = rest.split_once('"') else {
                continue;
            };
            let file = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            index.entry(name.to_owned()).or_default().insert(format!(
                "{file}:{} {}",
                i + 1,
                before.trim().trim_end_matches('(')
            ));
        }
    }
    Ok(())
}

fn registrations(
    vfs: &VirtualFileSystem,
    report: &xray_script::AnomalyBootstrapReport,
) -> Result<String, Box<dyn std::error::Error>> {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut locations = BTreeMap::new();
    cpp_classes(&base.join("src/xrGame"), base, &mut locations)?;
    let source = vfs.read_to_string_lossy("$game_scripts$class_registrator.script")?;
    let mut group = "";
    let mut result = Vec::new();
    let mut accounted = BTreeSet::new();
    for (i, line) in source.lines().enumerate() {
        if let Some(header) = line.trim().strip_prefix("-- ")
            && header.contains("----")
        {
            group = header.split("--").next().unwrap().trim();
        }
        let tokens = lex(line.as_bytes());
        let Some(Token::Identifier(kind)) = tokens.first() else {
            continue;
        };
        if !matches!(kind.as_str(), "cs_register" | "c_register" | "s_register") {
            continue;
        }
        let args = tokens
            .iter()
            .filter_map(|t| {
                if let Token::String(v) = t {
                    Some(v.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let (client, server, id, label) = match (kind.as_str(), args.as_slice()) {
            ("cs_register", [c, s, id, n]) => (*c, *s, *id, *n),
            ("c_register", [c, id, n]) => (*c, "", *id, *n),
            ("s_register", [s, id, n]) => ("", *s, *id, *n),
            _ => return Err(format!("unresolved registration at line {}", i + 1).into()),
        };
        let missing = |name: &str| {
            report
                .missing_object_factory_classes
                .contains(&format!("Cannot register class {name}"))
        };
        let status = if missing(client) {
            accounted.insert(client.to_owned());
            "client unresolved; server not evaluated"
        } else if missing(server) {
            accounted.insert(server.to_owned());
            "server unresolved"
        } else if report
            .factory_entries
            .iter()
            .any(|(key, n)| key.trim_end() == id && n == label)
        {
            "registered; see separate constructor probe"
        } else {
            "unverified"
        };
        let refs = locations
            .get(client)
            .map(json_array)
            .unwrap_or_else(|| "[]".into());
        result.push(format!(r#"{{"line":{},"group":{},"client":{},"server":{},"clsid":{},"script_clsid":{},"status":{},"cpp_client_candidates":{}}}"#,i+1,json_string(group),json_string(client),json_string(server),json_string(id),json_string(label),json_string(status),refs));
    }
    if accounted.len() != report.missing_object_factory_classes.len() {
        return Err("registrator diagnostics differ from the script inventory".into());
    }
    Ok(result.join(",\n"))
}

fn is_declaration(tokens: &[Token], mut i: usize) -> bool {
    while i >= 2 && matches!(tokens[i - 1], Token::Symbol('.' | ':')) {
        i -= 2;
    }
    i > 0 && matches!(&tokens[i-1],Token::Identifier(word) if word=="function")
}

fn stable_trace(lines: &[String], base: &str) -> String {
    let clean = lines
        .iter()
        .map(|message| {
            message
                .replace(base, "$fs_root$")
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("[C]: at 0x") {
                        "\t[C]: <native>"
                    } else {
                        line
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect::<Vec<_>>();
    json_string_array(&clean)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = env::var_os("XRAY_ANOMALY_ROOT")
        .map(PathBuf::from)
        .ok_or("set XRAY_ANOMALY_ROOT to the stock Anomaly 1.5.2 installation")?;
    let output_path = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("docs/anomaly_1_5_2_lua_manifest.json"));
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(&root)?;
    let vfs = Arc::new(vfs);
    let mut engine = ScriptEngine::new_anomaly()?;
    engine.set_viewport(1920, 1080);
    engine.attach_vfs(Arc::clone(&vfs));
    let bootstrap = engine.bootstrap_anomaly("-fsltx manifest")?;
    let paths = vfs
        .list_files("$game_scripts$")?
        .into_iter()
        .filter(|path| path.ends_with(".script") || path.ends_with(".lua"))
        .collect::<Vec<_>>();

    let mut scripts = Vec::new();
    let mut modules = BTreeMap::<String, BTreeSet<String>>::new();
    let mut call_index = BTreeMap::<String, BTreeSet<String>>::new();
    for path in paths {
        let bytes = vfs.read_bytes(&path)?;
        let tokens = lex(&bytes);
        let mut callbacks = BTreeSet::new();
        let mut classes = BTreeSet::new();
        let mut requires = BTreeSet::new();
        let mut direct_calls = BTreeSet::new();
        let mut dotted_calls = BTreeSet::new();
        let mut method_calls = BTreeSet::new();
        let mut declared_functions = BTreeSet::new();
        let mut event_callbacks = BTreeSet::new();

        for index in 0..tokens.len() {
            if let Token::Identifier(identifier) = &tokens[index] {
                if identifier == "require" {
                    let argument = match tokens.get(index + 1) {
                        Some(Token::Symbol('(')) => tokens.get(index + 2),
                        Some(Token::String(_)) => tokens.get(index + 1),
                        _ => None,
                    };
                    if let Some(Token::String(module)) = argument {
                        requires.insert(module.clone());
                    }
                }
                if identifier == "class"
                    && let Some(Token::String(name)) = tokens.get(index + 1)
                {
                    let parent = match (tokens.get(index + 2), tokens.get(index + 3)) {
                        (Some(Token::Symbol('(')), Some(Token::Identifier(base))) => base.as_str(),
                        _ => "",
                    };
                    classes.insert(format!("{name}:{parent}"));
                }
                if matches!(
                    identifier.as_str(),
                    "RegisterScriptCallback"
                        | "SendScriptCallback"
                        | "UnregisterScriptCallback"
                        | "AddScriptCallback"
                ) && let Some(Token::String(name)) = tokens.get(index + 2)
                {
                    callbacks.insert(format!("{identifier}:{name}"));
                }
                if !is_lua_keyword(identifier)
                    && !is_declaration(&tokens, index)
                    && matches!(tokens.get(index + 1), Some(Token::Symbol('(')))
                {
                    match tokens.get(index.wrapping_sub(1)) {
                        Some(Token::Symbol(':')) => {
                            method_calls.insert(identifier.clone());
                            call_index
                                .entry(identifier.clone())
                                .or_default()
                                .insert(path.clone());
                        }
                        Some(Token::Symbol('.')) => {
                            dotted_calls.insert(identifier.clone());
                            call_index
                                .entry(identifier.clone())
                                .or_default()
                                .insert(path.clone());
                        }
                        _ => {
                            direct_calls.insert(identifier.clone());
                            call_index
                                .entry(identifier.clone())
                                .or_default()
                                .insert(path.clone());
                        }
                    }
                }
            }
            if matches!(tokens.get(index), Some(Token::Identifier(keyword)) if keyword == "function")
            {
                let mut cursor = index + 1;
                let mut name = match tokens.get(cursor) {
                    Some(Token::Identifier(name)) => name.clone(),
                    _ => continue,
                };
                cursor += 1;
                while matches!(
                    tokens.get(cursor),
                    Some(Token::Symbol('.') | Token::Symbol(':'))
                ) {
                    let separator = match tokens.get(cursor) {
                        Some(Token::Symbol(separator)) => *separator,
                        _ => unreachable!(),
                    };
                    if let Some(Token::Identifier(part)) = tokens.get(cursor + 1) {
                        name.push(separator);
                        name.push_str(part);
                        cursor += 2;
                    } else {
                        break;
                    }
                }
                if name.starts_with("On") || name.starts_with("on_") || name.contains(":On") {
                    event_callbacks.insert(name.clone());
                }
                declared_functions.insert(name);
            }
        }
        for module in &requires {
            modules
                .entry(module.clone())
                .or_default()
                .insert(path.clone());
        }
        scripts.push(format!(
            "{{\"path\":{},\"bytes\":{},\"required_modules\":{},\"declared_functions\":{},\"class_base_candidates\":{},\"literal_callbacks\":{},\"event_callback_candidates\":{},\"direct_call_symbols\":{},\"namespace_call_symbols\":{},\"method_call_symbols\":{}}}",
            json_string(&path),
            bytes.len(),
            json_array(&requires),
            json_array(&declared_functions),
            json_array(&classes),json_array(&callbacks),
            json_array(&event_callbacks),
            json_array(&direct_calls),
            json_array(&dotted_calls),
            json_array(&method_calls),
        ));
    }

    let module_index = modules
        .iter()
        .map(|(module, paths)| format!("{}:{}", json_string(module), json_array(paths)))
        .collect::<Vec<_>>()
        .join(",");
    let call_index = call_index
        .iter()
        .map(|(symbol, paths)| format!("{}:{}", json_string(symbol), json_array(paths)))
        .collect::<Vec<_>>()
        .join(",");
    let regs = registrations(&vfs, &bootstrap)?;
    let menu = match engine.probe_client_constructor("MAIN_MNU") {
        Ok(()) => json_string("constructor and _construct returned"),
        Err(err) => json_string(&err.message),
    };
    let entries = bootstrap
        .factory_entries
        .iter()
        .enumerate()
        .map(|(i, (key, name))| format!("[{i},{},{}]", json_string(key), json_string(name)))
        .collect::<Vec<_>>()
        .join(",");
    let base = root.to_string_lossy();
    let extra = format!(
        r#""viewport":[1920,1080],"post_bootstrap_MAIN_MNU_probe":{menu},"globals_before_scripts":{},"executed_registrators":{},"missing_registrators":{},"namespace_failures":{},"console_commands":{},"rejected_commands":{},"trace":{},"factory_index_clsid_name":[{}],"registrations":[{}]"#,
        json_string_array(&bootstrap.globals_before_scripts),
        json_string_array(&bootstrap.executed_registrators),
        json_string_array(&bootstrap.missing_registrators),
        stable_trace(&bootstrap.namespace_failures, &base),
        json_string_array(&bootstrap.console_commands),
        json_string_array(&bootstrap.rejected_commands),
        stable_trace(&bootstrap.trace, &base),
        entries,
        regs
    );
    let document = format!(
        "{{\"reference\":\"S.T.A.L.K.E.R. Anomaly 1.5.2 installed VFS\",\"analysis\":\"lexical static scan; call names are not resolved to Lua/C++ definitions; callback candidates are name heuristics\",\"script_count\":{},\"bootstrap_observation\":{{{extra},\"loaded_namespaces\":{},\"common_scripts\":{},\"class_registrators\":{},\"missing_object_factory_classes\":{},\"registered_script_classes\":{},\"object_factory_builtin_inventory_complete\":{}}},\"scripts\":[{}],\"module_to_scripts\":{{{}}},\"call_symbol_to_scripts\":{{{}}}}}\n",
        scripts.len(),
        json_string_array(&bootstrap.loaded_namespaces),
        json_string_array(&bootstrap.common_scripts),
        json_string_array(&bootstrap.class_registrators),
        json_string_array(&bootstrap.missing_object_factory_classes),
        bootstrap.registered_script_classes,
        bootstrap.object_factory_ids_complete,
        scripts.join(",\n"),
        module_index,
        call_index,
    );
    if env::args_os().nth(2).is_some_and(|s| s == "--check") {
        if fs::read(&output_path)? != document.as_bytes() {
            return Err("manifest differs from current VFS/bootstrap".into());
        }
        println!(
            "verified {} scripts and {} factory ids",
            scripts.len(),
            bootstrap.factory_entries.len()
        );
        return Ok(());
    }
    if let Some(parent) = output_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output_path, document)?;
    println!(
        "wrote {} Lua files to {}",
        scripts.len(),
        output_path.display()
    );
    Ok(())
}
