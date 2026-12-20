use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

fn collect_headers(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_headers(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "h") {
            out.push(path);
        }
    }
}

fn split_cpp_args(source: &str) -> Vec<String> {
    let mut args = Vec::new();
    let (mut parens, mut angles, mut brackets) = (0_i32, 0_i32, 0_i32);
    let (mut quote, mut escaped) = (None, false);
    let mut start = 0;
    for (index, ch) in source.char_indices() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active_quote {
                quote = None;
            }
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else {
            match ch {
                '(' => parens += 1,
                ')' => parens -= 1,
                '<' => angles += 1,
                '>' => angles -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                ',' if parens == 0 && angles == 0 && brackets == 0 => {
                    args.push(source[start..index].trim().to_owned());
                    start = index + ch.len_utf8();
                }
                _ => {}
            }
        }
    }
    args.push(source[start..].trim().to_owned());
    args
}

fn parenthesized_args(line: &str, from: usize) -> Option<Vec<String>> {
    let open = line[from..].find('(')? + from;
    let mut depth = 0_i32;
    let mut quote = None;
    let mut escaped = false;
    let mut end = None;
    for (offset, ch) in line[open..].char_indices() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active_quote {
                quote = None;
            }
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                end = Some(open + offset);
                break;
            }
        }
    }
    split_cpp_args(&line[open + 1..end?])
        .into_iter()
        .collect::<Vec<_>>()
        .into()
}

fn clsid_text(
    expression: &str,
    macros: &std::collections::HashMap<String, String>,
) -> Option<String> {
    let expression = expression.trim();
    if let Some(start) = expression.find("TEXT2CLSID(") {
        let literal = expression[start + "TEXT2CLSID(".len()..]
            .trim_start()
            .strip_prefix('"')?;
        let end = literal.find('"')?;
        let value = &literal[..end];
        if value.len() > 8 {
            return None;
        }
        return Some(format!("{value: <8}"));
    }
    macros.get(expression).cloned()
}

fn generate_object_factory_clsids(repo_root: &Path, out_dir: &Path) {
    let src_root = repo_root.join("src");
    let mut headers = Vec::new();
    collect_headers(&src_root, &mut headers);
    let mut macros = std::collections::HashMap::<String, String>::new();
    let mut aliases = Vec::new();
    for header in &headers {
        let Ok(bytes) = fs::read(header) else {
            continue;
        };
        let contents = String::from_utf8_lossy(&bytes);
        for line in contents.lines() {
            let Some(definition) = line.trim().strip_prefix("#define") else {
                continue;
            };
            let mut parts = definition.trim_start().splitn(2, char::is_whitespace);
            let Some(name) = parts.next().filter(|name| name.starts_with("CLSID_")) else {
                continue;
            };
            let expression = parts.next().unwrap_or("").trim();
            if let Some(start) = expression.find("MK_CLSID(") {
                if let Some(args) = parenthesized_args(expression, start + "MK_CLSID".len()) {
                    if args.len() == 8 {
                        let chars = args
                            .iter()
                            .map(|arg| {
                                let literal = arg.trim().strip_prefix('\'')?.strip_suffix('\'')?;
                                if literal.len() == 1 {
                                    Some(literal.to_owned())
                                } else {
                                    None
                                }
                            })
                            .collect::<Option<Vec<_>>>();
                        if let Some(chars) = chars {
                            macros.insert(name.to_owned(), chars.concat());
                        }
                    }
                }
            } else if let Some(start) = expression.find("TEXT2CLSID(") {
                if let Some(value) = clsid_text(&expression[start..], &macros) {
                    macros.insert(name.to_owned(), value);
                }
            } else if expression.starts_with("CLSID_") {
                aliases.push((name.to_owned(), expression.to_owned()));
            }
        }
    }
    for _ in 0..aliases.len() {
        for (alias, target) in &aliases {
            if let Some(value) = macros.get(target).cloned() {
                macros.insert(alias.clone(), value);
            }
        }
    }

    // The vendored reference is built for the normal, non-dedicated Anomaly client: NO_XR_GAME,
    // NO_SINGLE, BENCHMARK_BUILD and DEBUG are all undefined. Mirror these guards in
    // object_factory_register.cpp instead of inventing or hand-maintaining its class list.
    let registration_source = repo_root.join("src/xrServerEntities/object_factory_register.cpp");
    let source = fs::read_to_string(&registration_source).unwrap_or_else(|error| {
        panic!("could not read {}: {error}", registration_source.display())
    });
    let mut active = true;
    let mut conditions = Vec::<(bool, bool)>::new();
    let mut entries = Vec::<(String, String)>::new();
    let mut dedicated_return_seen = false;
    for line in source.lines() {
        let trimmed = line.trim();
        // register_classes returns here on the client; the following registrations are
        // reached only by a dedicated server, despite sharing the same preprocessor guard.
        if active && trimmed == "if (!g_dedicated_server)" {
            dedicated_return_seen = true;
            break;
        }
        let directive = trimmed.strip_prefix('#').map(str::trim_start).unwrap_or("");
        if directive.starts_with("ifndef NO_XR_GAME")
            || directive.starts_with("ifndef NO_SINGLE")
            || directive.starts_with("ifndef") && directive.contains("BENCHMARK_BUILD")
        {
            conditions.push((active, true));
            continue;
        }
        if directive.starts_with("ifdef DEBUG") {
            conditions.push((active, false));
            active = false;
            continue;
        }
        if directive.starts_with("else") {
            let (parent, branch) = conditions
                .last_mut()
                .expect("unmatched #else in object factory source");
            *branch = !*branch;
            active = *parent && *branch;
            continue;
        }
        if directive.starts_with("endif") {
            active = conditions
                .pop()
                .expect("unmatched #endif in object factory source")
                .0;
            continue;
        }
        if !active
            || trimmed.is_empty()
            || trimmed.starts_with("//")
            || !directive.is_empty() && trimmed.starts_with('#')
        {
            continue;
        }
        let (kind, marker) = if trimmed.starts_with("ADD_MP(") {
            ("ADD_MP", trimmed.find("ADD_MP").unwrap())
        } else if trimmed.starts_with("ADD(") {
            ("ADD", trimmed.find("ADD").unwrap())
        } else if trimmed.starts_with("add<") {
            ("add", trimmed.find("add<").unwrap())
        } else {
            continue;
        };
        let Some(args) = parenthesized_args(trimmed, marker + kind.len()) else {
            continue;
        };
        let (clsid_index, name_index) = match kind {
            "ADD_MP" => (4, 5),
            "ADD" => (2, 3),
            _ => (0, 1),
        };
        if args.len() <= name_index {
            continue;
        }
        let name = args[name_index].trim().trim_matches('"').to_owned();
        let clsid = clsid_text(&args[clsid_index], &macros).unwrap_or_else(|| {
            panic!(
                "unresolved object factory CLSID '{}' for '{name}'",
                args[clsid_index]
            )
        });
        assert!(
            clsid.len() == 8,
            "C++ TEXT2CLSID must yield eight bytes for {name}"
        );
        entries.push((clsid, name));
    }
    entries.sort();
    let unique_ids = entries
        .iter()
        .map(|entry| &entry.0)
        .collect::<std::collections::HashSet<_>>();
    let unique_names = entries
        .iter()
        .map(|entry| &entry.1)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(
        unique_ids.len(),
        entries.len(),
        "duplicate builtin CLSID in C++ object factory"
    );
    assert_eq!(
        unique_names.len(),
        entries.len(),
        "duplicate builtin script class name in C++ object factory"
    );
    assert!(dedicated_return_seen, "client factory return not found; review the C++ source");
    assert_eq!(
        entries.len(),
        151,
        "C++ object factory inventory changed; review its build guards"
    );

    let mut generated = String::from(
        "// Generated from src/xrServerEntities/object_factory_register.cpp and CLSID macros.\npub const BUILTIN_SCRIPT_CLSIDS: &[(&str, &str)] = &[\n",
    );
    for (clsid, name) in entries {
        generated.push_str(&format!("    ({clsid:?}, {name:?}),\n"));
    }
    generated.push_str("];\n");
    fs::write(out_dir.join("object_factory_clsids.rs"), generated)
        .expect("could not write generated object-factory CLSID inventory");
}

fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&source_path, &destination_path)?;
        } else if kind.is_file() {
            fs::copy(source_path, destination_path)?;
        }
    }
    Ok(())
}

fn main() {
    println!("cargo:rerun-if-changed=native/lua_bridge.c");
    println!("cargo:rerun-if-changed=native/lua_compat.cpp");
    println!("cargo:rerun-if-changed=native/level_objects.inc");
    println!("cargo:rerun-if-changed=native/vector_methods.inc");
    println!("cargo:rerun-if-changed=native/vector_exports.inc");
    println!("cargo:rerun-if-changed=../../src/3rd party/luajit-2");
    println!("cargo:rerun-if-changed=../../src/3rd party/luabind");
    println!("cargo:rerun-if-changed=../../src/3rd party/lua-extensions");
    println!("cargo:rerun-if-changed=../../src/xrServerEntities/object_factory_register.cpp");
    println!("cargo:rerun-if-changed=../../src/xrServerEntities/clsid_game.h");
    println!("cargo:rerun-if-changed=../../src/xrEngine/std_classes.h");

    let target = env::var("TARGET").expect("Cargo did not set TARGET");
    if !target.ends_with("-pc-windows-msvc") {
        panic!(
            "xray-script currently builds the bundled LuaJIT only for Windows MSVC (target: {target})"
        );
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let source_root = manifest_dir.join("../../src/3rd party/luajit-2");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let repo_root = manifest_dir.join("../..");
    generate_object_factory_clsids(&repo_root, &out_dir);
    let staged_root = out_dir.join("luajit-2.0.4");
    if staged_root.exists() {
        fs::remove_dir_all(&staged_root).expect("could not clear the staged LuaJIT source copy");
    }
    copy_tree(&source_root, &staged_root).expect("could not stage the bundled LuaJIT source");

    // Rust's final MSVC link does not request whole-program LTCG. Build the vendored library
    // with the same optimized code but without embedding LTCG-only objects in the static archive.
    let build_bat = staged_root.join("src/msvcbuild.bat");
    let build_source = fs::read_to_string(&build_bat).expect("could not read staged msvcbuild.bat");
    let build_source = build_source.replace(" /GL", "").replace(" /LTCG", "");
    fs::write(&build_bat, build_source).expect("could not prepare staged msvcbuild.bat");

    let program_files_x86 = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .expect("ProgramFiles(x86) is unavailable; Visual Studio Build Tools is required");
    let vswhere = program_files_x86.join("Microsoft Visual Studio/Installer/vswhere.exe");
    let vswhere_output = Command::new(&vswhere)
        .args(["-latest", "-products", "*", "-property", "installationPath"])
        .output()
        .unwrap_or_else(|error| panic!("could not run {}: {error}", vswhere.display()));
    if !vswhere_output.status.success() {
        panic!("vswhere did not find a Visual Studio installation with C++ Build Tools");
    }
    let vs_root = PathBuf::from(String::from_utf8_lossy(&vswhere_output.stdout).trim());
    let vcvars = vs_root.join("VC/Auxiliary/Build/vcvars64.bat");
    if !vcvars.is_file() {
        panic!(
            "Visual Studio x64 C++ environment was not found at {}",
            vcvars.display()
        );
    }

    let native_dir = manifest_dir.join("native");
    let bridge_source = native_dir.join("lua_bridge.c");
    let bridge_object = out_dir.join("xray_lua_bridge.obj");
    let bridge_library = out_dir.join("xray_lua_bridge.lib");
    let compat_library = out_dir.join("xray_lua_compat.lib");
    let staged_src = staged_root.join("src");
    let build_driver = out_dir.join("build_luajit.bat");
    let third_party_root = repo_root.join("src/3rd party");
    let luabind_root = repo_root.join("src/3rd party/luabind");
    let extensions_root = repo_root.join("src/3rd party/lua-extensions");
    let compat_source = native_dir.join("lua_compat.cpp");
    let mut driver = format!(
        "@echo off\r\n\
         call \"{}\"\r\n\
         if errorlevel 1 exit /b %errorlevel%\r\n\
         cd /d \"{}\"\r\n\
         if errorlevel 1 exit /b %errorlevel%\r\n\
         call msvcbuild.bat static\r\n\
         if errorlevel 1 exit /b %errorlevel%\r\n\
         cl /nologo /c /O2 /MD /I \"{}\" /Fo\"{}\" \"{}\"\r\n\
         if errorlevel 1 exit /b %errorlevel%\r\n\
         lib /nologo /OUT:\"{}\" \"{}\"\r\n\
         if errorlevel 1 exit /b %errorlevel%\r\n",
        vcvars.display(),
        staged_src.display(),
        staged_src.display(),
        bridge_object.display(),
        bridge_source.display(),
        bridge_library.display(),
        bridge_object.display()
    );

    // Keep the compatibility ABI deliberately narrow. Luabind and the X-Ray Lua extensions
    // are compiled from the vendored reference sources; engine-specific C++ exports stay Rust-owned.
    let sources = [
        "luabind/src/class.cpp",
        "luabind/src/class_info.cpp",
        "luabind/src/class_registry.cpp",
        "luabind/src/class_rep.cpp",
        "luabind/src/create_class.cpp",
        "luabind/src/error.cpp",
        "luabind/src/find_best_match.cpp",
        "luabind/src/function.cpp",
        "luabind/src/implicit_cast.cpp",
        "luabind/src/link_compatibility.cpp",
        "luabind_memory.cpp",
        "luabind/src/object.cpp",
        "luabind/src/object_rep.cpp",
        "luabind/src/open.cpp",
        "luabind/src/pcall.cpp",
        "luabind/src/ref.cpp",
        "luabind/src/scope.cpp",
        "luabind/src/stack_content_by_name.cpp",
        "luabind/src/weak_ref.cpp",
        "luabind/src/wrapper_base.cpp",
    ];
    let mut compat_objects = Vec::new();
    for (index, relative) in sources.iter().enumerate() {
        let mut source = luabind_root.join(relative);
        // Release Luabind assumes all base classes exist. Retain the vendored stage1/2
        // validation even while the engine has only a subset of X-Ray exports.
        if relative.ends_with("create_class.cpp") {
            let cpp = fs::read_to_string(&source).expect("read luabind class creation");
            assert_eq!(cpp.matches("#ifndef LUABIND_NO_ERROR_CHECKING").count(), 2);
            source = out_dir.join("checked_create_class.cpp");
            fs::write(
                &source,
                cpp.replace("#ifndef LUABIND_NO_ERROR_CHECKING", "#if 1")
                    .replace(
                        "if (!is_class_rep(L, 1))",
                        "if (lua_type(L, 1) != LUA_TUSERDATA || !is_class_rep(L, 1))",
                    ),
            )
            .unwrap();
        }
        if relative.ends_with("class_rep.cpp") {
            // In release builds the vendor bypasses matching single overloads and
            // indexes an empty constructor list. Keep the matcher, omit debug-only
            // formatting (it depends on unavailable debug signatures).
            let cpp = fs::read_to_string(&source).unwrap();
            let mut checked = String::new();
            let mut lines = cpp.lines();
            let mut constructors = 0;
            let mut methods = 0;
            while let Some(line) = lines.next() {
                let t = line.trim();
                if matches!(
                    t,
                    "if (rep->overloads.size() == 1)" | "if (rep->overloads().size() == 1)"
                ) {
                    // Remove the unchecked single-candidate branch. Leave the block
                    // around find_best_match in place for the release preprocessor path.
                    for expected in ["{", "match_index = 0;", "}", "else"] {
                        assert_eq!(lines.next().map(str::trim), Some(expected));
                    }
                    if t.contains("overloads.size") {
                        checked.push_str("if (rep->overloads.empty()) return luaL_error(L, \"class has no public constructor\");\n");
                    }
                    continue;
                }
                checked.push_str(line);
                checked.push('\n');
                if t.starts_with("found = find_best_match(L, &rep->overloads.front()") {
                    constructors += 1;
                    checked.push_str("if (!found || match_index < 0 || ambiguous) return luaL_error(L, \"invalid constructor arguments\");\n");
                }
                if t.starts_with("found = find_best_match(L, begin_value,") {
                    methods += 1;
                    checked.push_str("if (!found || ambiguous) return luaL_error(L, \"invalid arguments to %s\", rep->name);\n");
                }
            }
            assert_eq!(
                (constructors, methods),
                (2, 1),
                "unexpected Luabind dispatcher layout"
            );
            // A Lua error under Win64 is an SEH unwind. Never retry a failed
            // binding, as the original release catch-all would do.
            let start = checked
                .find("bool success = true;\n        try")
                .expect("release dispatcher");
            let end = start + checked[start..].find("#endif").unwrap();
            checked.replace_range(start..end, "const overload_rep& o = rep->overloads()[match_index];\nif (force_static_call && !o.has_static()) return luaL_error(L, \"pure virtual function called\");\nreturn o.call(L, force_static_call != 0);\n");
            // The native-base branch leaves the super closure (and therefore
            // the last instance) in _G. Scope it to the constructor, including
            // nested constructors and failure paths. The original local ref
            // owns a second copy of the object table until explicitly reset.
            let entry = "bool has_bases = !crep->bases().empty();";
            let init = "lua_call(L, args, 0);";
            assert_eq!(checked.matches(entry).count(), 1);
            assert_eq!(checked.matches(init).count(), 1);
            checked = checked
                .replace(
                    entry,
                    &format!(
                        r#"{entry}
                int previous_super = LUA_NOREF;
                if (has_bases) {{
                    lua_pushliteral(L, "super");
                    lua_rawget(L, LUA_GLOBALSINDEX);
                    previous_super = detail::ref(L);
                }}"#
                    ),
                )
                .replace(
                    init,
                    r#"
                int status = lua_pcall(L, args, 0, 0);
                if (has_bases) {
                    lua_pushliteral(L, "super");
                    if (previous_super >= 0) detail::getref(L, previous_super);
                    else lua_pushnil(L);
                    lua_rawset(L, LUA_GLOBALSINDEX);
                    detail::unref(L, previous_super);
                }
                ref.reset();
                if (status != 0) return lua_error(L);
            "#,
                );
            source = out_dir.join("checked_class_rep.cpp");
            fs::write(&source, checked).unwrap();
        }
        let object = out_dir.join(format!("luabind_{index}.obj"));
        compat_objects.push(object.clone());
        driver.push_str(&format!(
            "cl /nologo /c /O2 /MD /std:c++17 /EHs-c- /DLUABIND_BUILDING /DLUABIND_NO_EXCEPTIONS /DWIN32 /DNDEBUG /D_SECURE_SCL=0 /D_HAS_ITERATOR_DEBUGGING=0 /I \"{}\" /I \"{}\" /I \"{}\" /I \"{}\" /I \"{}\" /Fo\"{}\" \"{}\"\r\nif errorlevel 1 exit /b %errorlevel%\r\n",
            staged_src.display(),
            third_party_root.display(),
            repo_root.join("sdk/include").display(),
            luabind_root.display(),
            luabind_root.join("luabind/src").display(),
            object.display(),
            source.display()
        ));
    }

    let extension_sources = [
        ("lua_compat", compat_source, true),
        (
            "lua_additional_libs",
            extensions_root.join("script_additional_libs.cpp"),
            true,
        ),
        ("lua_lfs", extensions_root.join("lfs.c"), false),
        ("lua_marshal", extensions_root.join("lmarshal.c"), false),
    ];
    for (name, source, cpp) in extension_sources {
        let object = out_dir.join(format!("{name}.obj"));
        compat_objects.push(object.clone());
        let language = if cpp {
            "/TP /bigobj /std:c++17 /EHs-c- /DLUABIND_NO_EXCEPTIONS /DLUABIND_BUILDING"
        } else {
            "/TC"
        };
        driver.push_str(&format!(
            "cl /nologo /c /O2 /MD {language} /I \"{}\" /I \"{}\" /I \"{}\" /I \"{}\" /I \"{}\" /I \"{}\" /Fo\"{}\" \"{}\"\r\nif errorlevel 1 exit /b %errorlevel%\r\n",
            staged_src.display(),
            extensions_root.display(),
            third_party_root.display(),
            repo_root.join("sdk/include").display(),
            repo_root.join("src").display(),
            repo_root.join("src/3rd party/luabind").display(),
            object.display(),
            source.display()
        ));
    }
    let object_args = compat_objects
        .iter()
        .map(|path| format!("\"{}\"", path.display()))
        .collect::<Vec<_>>()
        .join(" ");
    driver.push_str(&format!(
        "lib /nologo /OUT:\"{}\" {}\r\nif errorlevel 1 exit /b %errorlevel%\r\n",
        compat_library.display(),
        object_args
    ));
    fs::write(&build_driver, driver).expect("could not write the LuaJIT build driver");

    let status = Command::new("cmd.exe")
        .args(["/d", "/c", "call"])
        .arg(&build_driver)
        .current_dir(&out_dir)
        .status()
        .expect("could not start the LuaJIT MSVC build");
    if !status.success() {
        panic!("building the bundled LuaJIT 2.0.4 static library failed with {status}");
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-search=native={}", staged_src.display());
    println!("cargo:rustc-link-lib=static=xray_lua_bridge");
    println!("cargo:rustc-link-lib=static=xray_lua_compat");
    println!("cargo:rustc-link-lib=static=lua51");
}
