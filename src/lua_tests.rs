//! Runs the Luau tests in `lua/tests/`, inside the same runtime as ppm.
//!
//! A `*_test.luau` file declares its cases with `ppm.test(name, body)`. Each
//! case gets a fresh runtime with the built-ins loaded, so what it replaces
//! doesn't leak. `ppm.test` and `ppm.run_entry` exist only here.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Function, Lua, Table};

use crate::script::{Action, Invocation, Script, tests::host};
use crate::view::slashed;

fn find(entries: &[Rc<Action>], keys: &[char]) -> Option<Rc<Action>> {
    let (first, rest) = keys.split_first()?;
    let action = entries.iter().find(|a| a.key == Some(*first))?;
    if rest.is_empty() {
        Some(action.clone())
    } else {
        find(action.children()?, rest)
    }
}

/// A runtime with `file` loaded, and the cases it declared, by name.
fn load(file: &Path) -> mlua::Result<(Lua, Table)> {
    let script = Rc::new(Script::load(host(), None, None).expect("built-ins load"));
    let lua = script.lua().clone();
    let api: Table = lua.globals().get("ppm")?;
    let cases = lua.create_table()?;
    let declared = cases.clone();
    api.set(
        "test",
        lua.create_function(move |_, (name, body): (String, Function)| {
            if declared.contains_key(name.as_str())? {
                return Err(mlua::Error::runtime(format!("two tests named \"{name}\"")));
            }
            declared.set(name, body)
        })?,
    )?;
    // `ppm.run_entry(kind, keys, ctx)` chooses a menu entry as the user would.
    let run_entry =
        lua.create_function(move |_, (kind, keys, context): (String, String, Table)| {
            let menu = script.menu(&kind, &context);
            let path: Vec<char> = keys.chars().collect();
            let action = find(&menu, &path)
                .ok_or_else(|| mlua::Error::runtime(format!("no {kind} entry \"{keys}\"")))?;
            script.run(&Invocation { action, context });
            Ok(())
        })?;
    api.set("run_entry", run_entry)?;
    let code = fs::read_to_string(file)?;
    lua.load(code)
        .set_name(format!("@{}", slashed(file)))
        .exec()?;
    Ok((lua, cases))
}

#[test]
fn lua_tests_pass() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("lua/tests");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with("_test.luau"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no tests in {}", dir.display());

    let mut failures = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let mut cases: Vec<String> = match load(&file) {
            Ok((_lua, cases)) => cases
                .pairs::<String, Function>()
                .map(|pair| pair.expect("ppm.test checked the types").0)
                .collect(),
            Err(e) => {
                failures.push(format!("{name}: {e}"));
                continue;
            }
        };
        cases.sort();
        if cases.is_empty() {
            failures.push(format!("{name}: no tests"));
        }
        for case in cases {
            let result = load(&file)
                .and_then(|(_lua, cases)| cases.get::<Function>(case.as_str())?.call::<()>(()));
            if let Err(e) = result {
                failures.push(format!("{name}: {case}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}
