//! The Luau runtime: the `ppm` API, actions, key bindings and views.
//!
//! The built-in views and actions in `lua/` run first, then the user's
//! `init.luau`. The core only knows what they register.
//!
//! Item tables hold data such as branch names that other people choose, so
//! commands take it as separate arguments or environment variables, never as
//! part of a shell script.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

use anyhow::{Context as _, Result, anyhow};
use mlua::serde::SerializeOptions;
use mlua::{Function, Lua, LuaSerdeExt, LuaString, MultiValue, Table, Value, Variadic};

use crate::db::Db;
use crate::jobs::{self, Job, Jobs};
use crate::keys;
use crate::view::slashed;
use crate::zoxide::{self, Dir};

pub const HERDR_MODULE: (&str, &str) = ("herdr.luau", include_str!("../lua/herdr.luau"));

/// The built-in scripts, in load order.
pub const DEFAULTS: [(&str, &str); 9] = [
    ("lib.luau", include_str!("../lua/lib.luau")),
    ("actions.luau", include_str!("../lua/actions.luau")),
    ("dirs.luau", include_str!("../lua/dirs.luau")),
    ("repos.luau", include_str!("../lua/repos.luau")),
    ("prs.luau", include_str!("../lua/prs.luau")),
    ("sessions.luau", include_str!("../lua/sessions.luau")),
    ("jobs.luau", include_str!("../lua/jobs.luau")),
    ("jira.luau", include_str!("../lua/jira.luau")),
    ("keys.luau", include_str!("../lua/keys.luau")),
];
/// The absolute form of `dir`, if it has every built-in script.
pub fn check_lua_dir(dir: &Path) -> Result<PathBuf> {
    let dir = std::path::absolute(dir)?;
    for (name, _) in std::iter::once(HERDR_MODULE).chain(DEFAULTS) {
        let path = dir.join(name);
        anyhow::ensure!(path.is_file(), "no such script: {}", path.display());
    }
    Ok(dir)
}
/// Written by `--init-config`.
pub const TEMPLATE: &str = include_str!("../lua/init.luau");

/// Item fields passed to commands as environment variables.
const VARS: [(&str, &str); 7] = [
    ("dir", "PPM_DIR"),
    ("name", "PPM_NAME"),
    ("root", "PPM_ROOT"),
    ("branch", "PPM_BRANCH"),
    ("repo", "PPM_REPO"),
    ("url", "PPM_URL"),
    ("file", "PPM_FILE"),
];

/// Built-in commands that keys can be bound to. `view:<name>` also works.
pub const COMMANDS: [&str; 18] = [
    "up",
    "down",
    "page_up",
    "page_down",
    "top",
    "bottom",
    "back",
    "quit",
    "confirm",
    "actions",
    "open",
    "next_pane",
    "prev_pane",
    "filter",
    "clear_filter",
    "next_view",
    "reload",
    "cd",
];

/// Modes that aren't a view or a view's section.
pub const SPECIAL_MODES: [&str; 8] = [
    "global",
    "list",
    "sections",
    "pager",
    "menu",
    "menu_filter",
    "section_filter",
    "picker",
];

#[derive(Clone)]
pub enum Target {
    Command(String),
    /// The menu entry with this key, without opening the menu.
    /// Keys of the entry and of the groups it is in.
    Entry(String),
    Function {
        function: Function,
        /// Suspend the UI, as menu actions do.
        terminal: bool,
        pause: bool,
        quit: bool,
    },
}

#[derive(Clone)]
pub struct Binding {
    pub mode: String,
    pub key: String,
    pub target: Target,
    /// Label of a clickable footer button.
    pub button: Option<String>,
    /// Footer hint.
    pub help: Option<String>,
}

#[derive(Clone)]
enum Run {
    Shell(String),
    Lua(Function),
    /// A submenu.
    Group(Vec<Rc<Action>>),
}

#[derive(Clone)]
pub struct Action {
    pub key: Option<char>,
    pub label: String,
    run: Run,
    when: Option<Function>,
    pause: bool,
    quit: bool,
    /// Runs while the screen stays up, for actions that only drive ppm.
    inline: bool,
}

impl Action {
    /// The entries of a group; `None` for one that does something.
    pub fn children(&self) -> Option<&[Rc<Action>]> {
        match &self.run {
            Run::Group(actions) => Some(actions),
            _ => None,
        }
    }

    /// A key binding that needs the terminal runs like a menu entry.
    pub fn bound(key: &str, function: Function, pause: bool, quit: bool) -> Self {
        Self {
            key: None,
            label: key.to_string(),
            run: Run::Lua(function),
            when: None,
            pause,
            quit,
            inline: false,
        }
    }

    pub fn renamed(&self, label: String) -> Self {
        Self {
            label,
            ..self.clone()
        }
    }

    /// The function to call without suspending the screen, if it is like that.
    pub fn inline(&self) -> Option<&Function> {
        match &self.run {
            Run::Lua(function) if self.inline => Some(function),
            _ => None,
        }
    }
}

/// An action together with the item it was invoked on.
pub struct Invocation {
    pub action: Rc<Action>,
    pub context: Table,
}

/// Text for the full-screen viewer.
#[derive(Debug, Default)]
pub struct Page {
    pub title: String,
    pub text: String,
    pub diff: bool,
}

/// A list to choose from, such as the files of a directory.
pub struct Pick {
    pub title: String,
    pub lines: Vec<String>,
    /// The item a line stands for.
    pub item: Function,
    /// Keys of the menu entry `enter` runs; without it, enter opens the menu.
    pub enter: Option<String>,
}

/// A request to the UI, applied once Lua has returned.
pub enum Event {
    /// A view's items were replaced.
    Set(String),
    /// One item (or all) needs its row and detail rebuilt.
    Refresh(String, Option<String>),
    /// A view, and what to put in its filter.
    Show(String, Option<String>),
    Select(String, String),
    Message(String),
    Flash(String),
    Copy(String),
    Page(Page),
    Pick(Pick),
    Command(String),
    Cd(PathBuf),
    Quit,
}

/// How a callback ended.
pub struct Outcome {
    pub ok: bool,
    /// A key binding declined the key.
    pub pass: bool,
}

#[derive(Default)]
struct Shared {
    actions: Vec<(String, Rc<Action>)>,
    providers: Vec<(String, Function)>,
    bindings: Vec<Binding>,
    /// View names in registration order, which is also the tab order.
    views: Vec<String>,
    /// Where commands run; only callbacks have one.
    context: Option<Table>,
    /// Whether the UI is suspended, so programs may use the terminal.
    terminal: bool,
    events: Vec<Event>,
    /// Callbacks waiting for a spawned program.
    jobs: HashMap<u64, (Function, Option<Table>)>,
    next_job: u64,
    /// What is typed into the current view's filter.
    filter: String,
}

/// What the scripts need from the host.
pub struct Host {
    pub store: Rc<Db>,
    /// zoxide's entries merged with our visits, best first.
    pub dirs: Vec<Dir>,
}

pub struct Script {
    lua: Lua,
    shared: Rc<RefCell<Shared>>,
    jobs: Rc<Jobs>,
}

fn error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(message.into())
}

fn db_error(e: anyhow::Error) -> mlua::Error {
    error(format!("{e:#}"))
}

/// Reject misspelled fields instead of silently ignoring them.
fn check_fields(table: &Table, allowed: &[&str]) -> mlua::Result<()> {
    for pair in table.pairs::<String, Value>() {
        let (key, _) = pair?;
        if !allowed.contains(&key.as_str()) {
            return Err(error(format!("unknown field \"{key}\"")));
        }
    }
    Ok(())
}

fn field(table: &Table, name: &str) -> Option<String> {
    match table.get::<Value>(name) {
        Ok(Value::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    }
}

/// Working directory for an item: `cwd`, else `dir`, else somewhere harmless.
fn working_dir(context: Option<&Table>) -> PathBuf {
    context
        .into_iter()
        .flat_map(|c| ["cwd", "dir"].map(|name| field(c, name)))
        .flatten()
        .map(PathBuf::from)
        .find(|p| p.is_dir())
        .or_else(env::home_dir)
        .unwrap_or_else(env::temp_dir)
}

fn variables(context: Option<&Table>) -> Vec<(&'static str, OsString)> {
    let Some(context) = context else {
        return Vec::new();
    };
    VARS.iter()
        .filter_map(|&(name, var)| field(context, name).map(|v| (var, v.into())))
        .collect()
}

fn item_command(context: Option<&Table>, program: &str) -> Command {
    let mut command = jobs::command(program);
    command.current_dir(working_dir(context));
    for (_, var) in VARS {
        command.env_remove(var);
    }
    command.envs(variables(context));
    command
}

/// A command string run by the system's shell.
fn shell(context: Option<&Table>, script: &str) -> Command {
    #[cfg(unix)]
    {
        let mut command = item_command(context, "sh");
        command.args(["-c", script]);
        command
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut command = item_command(context, "cmd");
        // cmd doesn't understand the quoting Rust would add.
        command.raw_arg(format!("/D /S /C \"{script}\""));
        command
    }
}

/// Files below `dir`, shallowest first, as paths relative to it. Hidden entries
/// and `node_modules` are skipped.
fn walk(dir: &Path, limit: usize) -> Vec<String> {
    let mut found = Vec::new();
    let mut queue = std::collections::VecDeque::from([dir.to_path_buf()]);
    while let Some(current) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            // `file_type` doesn't follow symlinks, which avoids cycles.
            match entry.file_type() {
                Ok(t) if t.is_dir() => queue.push_back(entry.path()),
                Ok(_) => {
                    let path = entry.path();
                    found.push(slashed(path.strip_prefix(dir).unwrap_or(&path)));
                    if found.len() >= limit {
                        return found;
                    }
                }
                Err(_) => {}
            }
        }
    }
    found
}

fn parse_action(spec: &Table) -> mlua::Result<Action> {
    check_fields(
        spec,
        &[
            "on", "key", "label", "run", "actions", "when", "pause", "quit", "inline",
        ],
    )?;
    let key = match spec.get::<Option<String>>("key")? {
        Some(key) => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c != '/' => Some(c),
                _ => return Err(error("\"key\" must be one character other than /")),
            }
        }
        None => None,
    };
    let run = match (
        spec.get::<Value>("run")?,
        spec.get::<Option<Vec<Table>>>("actions")?,
    ) {
        (Value::String(script), None) => Run::Shell(script.to_str()?.to_string()),
        (Value::Function(function), None) => Run::Lua(function),
        (Value::Nil, Some(actions)) => Run::Group(
            actions
                .iter()
                .map(|spec| parse_action(spec).map(Rc::new))
                .collect::<mlua::Result<_>>()?,
        ),
        _ => {
            return Err(error(
                "an action needs \"run\" (a command or function) or \"actions\", not both",
            ));
        }
    };
    let inline = spec.get::<Option<bool>>("inline")?.unwrap_or(false);
    if inline && !matches!(run, Run::Lua(_)) {
        return Err(error("an \"inline\" action runs a function"));
    }
    Ok(Action {
        inline,
        key,
        label: spec
            .get::<Option<String>>("label")?
            .ok_or_else(|| error("an action needs a \"label\""))?,
        run,
        when: spec.get("when")?,
        pause: spec.get::<Option<bool>>("pause")?.unwrap_or(false),
        quit: spec.get::<Option<bool>>("quit")?.unwrap_or(false),
    })
}

/// `action` without the entry at `path`, or `None` if it is that entry.
fn prune(action: Rc<Action>, path: &[char]) -> Option<Rc<Action>> {
    let Some((&first, rest)) = path.split_first() else {
        return Some(action);
    };
    if action.key != Some(first) {
        return Some(action);
    }
    if rest.is_empty() {
        return None;
    }
    let Some(children) = action.children() else {
        return Some(action);
    };
    let children = children
        .iter()
        .filter_map(|child| prune(child.clone(), rest))
        .collect();
    Some(Rc::new(Action {
        run: Run::Group(children),
        ..(*action).clone()
    }))
}

/// Keep what applies to `context`. A later entry replaces an earlier one with
/// the same key, except that two groups are merged.
fn resolve(
    candidates: &[Rc<Action>],
    context: &Table,
    errors: &mut Vec<mlua::Error>,
) -> Vec<Rc<Action>> {
    let mut menu: Vec<Rc<Action>> = Vec::new();
    for action in candidates {
        let wanted = match &action.when {
            Some(when) => when.call::<bool>(context),
            None => Ok(true),
        };
        match wanted {
            Ok(true) => {}
            Ok(false) => continue,
            Err(e) => {
                errors.push(e);
                continue;
            }
        }
        let same = |a: &&mut Rc<Action>| a.key.is_some() && a.key == action.key;
        let Some(earlier) = menu.iter_mut().find(same) else {
            menu.push(action.clone());
            continue;
        };
        *earlier = match (earlier.children(), action.children()) {
            (Some(old), Some(new)) => Rc::new(Action {
                run: Run::Group([old, new].concat()),
                ..(**action).clone()
            }),
            _ => action.clone(),
        };
    }
    menu.into_iter()
        .filter_map(|action| {
            let Some(children) = action.children() else {
                return Some(action);
            };
            let children = resolve(children, context, errors);
            // An empty group would be a dead end.
            (!children.is_empty()).then(|| {
                Rc::new(Action {
                    run: Run::Group(children),
                    ..(*action).clone()
                })
            })
        })
        .collect()
}

fn check_command(name: &str) -> mlua::Result<()> {
    if COMMANDS.contains(&name) || name.starts_with("view:") {
        Ok(())
    } else {
        Err(error(format!("unknown command \"{name}\"")))
    }
}

fn parse_target(target: Value, options: Option<&Table>) -> mlua::Result<Option<Target>> {
    let flag = |name: &str| -> mlua::Result<bool> {
        let value = options.map(|o| o.get::<Option<bool>>(name)).transpose()?;
        Ok(value.flatten().unwrap_or(false))
    };
    Ok(match target {
        Value::Boolean(false) => None,
        Value::String(name) => {
            let name = name.to_str()?.to_string();
            match name.strip_prefix("entry:").filter(|keys| !keys.is_empty()) {
                Some(keys) => Some(Target::Entry(keys.to_string())),
                None => {
                    check_command(&name)?;
                    Some(Target::Command(name))
                }
            }
        }
        Value::Function(function) => Some(Target::Function {
            function,
            terminal: flag("terminal")?,
            pause: flag("pause")?,
            quit: flag("quit")?,
        }),
        _ => return Err(error("bind to a command name, a function or false")),
    })
}

/// Flush C's buffers, so `print` output appears before the UI returns.
fn flush() {
    let _ = io::stdout().flush();
    #[cfg(unix)]
    // SAFETY: a null stream asks fflush to flush every output stream.
    unsafe {
        libc::fflush(std::ptr::null_mut());
    }
}

fn read_line() -> Option<String> {
    flush();
    let mut line = String::new();
    match io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_string()),
    }
}

/// Seconds since the epoch for `YYYY-MM-DDTHH:MM:SSZ`.
fn parse_utc(text: &str) -> Option<u64> {
    let field = |range: std::ops::Range<usize>| text.get(range)?.parse::<u64>().ok();
    let (year, month, day) = (field(0..4)?, field(5..7)?, field(8..10)?);
    if year < 1970 || !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    // Days from the civil date, counting years from March so leap days come last.
    let year = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = year * 365 + year / 4 - year / 100 + year / 400 + day_of_year - 719_468;
    Some(days * 86_400 + field(11..13)? * 3600 + field(14..16)? * 60 + field(17..19)?)
}

/// Git work trees at most `depth` levels below `dir`.
fn find_repos(dir: &Path, depth: usize, found: &mut Vec<String>) {
    if dir.join(".git").exists() {
        found.push(slashed(dir));
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        // `file_type` doesn't follow symlinks, which avoids cycles.
        if !hidden && entry.file_type().is_ok_and(|t| t.is_dir()) {
            find_repos(&entry.path(), depth - 1, found);
        }
    }
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix('~'), env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches('/')),
        _ => path.into(),
    }
}

impl Script {
    /// The built-in scripts only.
    #[cfg(test)]
    pub fn new(host: Host) -> Result<Self> {
        Self::built_ins(host, None)
    }

    fn built_ins(host: Host, lua_dir: Option<&Path>) -> Result<Self> {
        use std::borrow::Cow;

        let lua_dir = lua_dir.map(std::path::absolute).transpose()?;
        let source = |(name, embedded): (&'static str, &'static str)| {
            if let Some(dir) = &lua_dir {
                let path = dir.join(name);
                let code = fs::read_to_string(&path)
                    .with_context(|| format!("cannot read {}", path.display()))?;
                Ok::<_, anyhow::Error>((
                    Cow::Owned(path.to_string_lossy().into_owned()),
                    Cow::Owned(code),
                ))
            } else {
                Ok((Cow::Borrowed(name), Cow::Borrowed(embedded)))
            }
        };
        let script = Self {
            lua: Lua::new(),
            shared: Rc::default(),
            jobs: Rc::new(Jobs::new()),
        };
        script.install(host).map_err(|e| anyhow!("{e}"))?;
        let (name, code) = source(HERDR_MODULE)?;
        let herdr: Table = script
            .lua
            .load(code.as_ref())
            .set_name(format!("@{name}"))
            .eval()
            .map_err(|e| anyhow!("{e}"))?;
        script
            .lua
            .register_module("@ppm/herdr", herdr)
            .map_err(|e| anyhow!("{e}"))?;
        for default in DEFAULTS {
            let (name, code) = source(default)?;
            script.exec(&code, &name)?;
        }
        Ok(script)
    }

    /// The built-ins, then the user's files from the config directory.
    pub fn load(host: Host, config: Option<&Path>, lua_dir: Option<&Path>) -> Result<Self> {
        let script = Self::built_ins(host, lua_dir)?;
        for path in config.map(user_files).transpose()?.unwrap_or_default() {
            let code = fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            script.exec(&code, &path.display().to_string())?;
        }
        script.check_modes()?;
        Ok(script)
    }

    #[cfg(test)]
    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    pub fn exec(&self, code: &str, name: &str) -> Result<()> {
        self.lua
            .load(code)
            .set_name(format!("@{name}"))
            .exec()
            .map_err(|e| anyhow!("{e}"))
    }

    /// A binding for a view that doesn't exist is a typo.
    fn check_modes(&self) -> Result<()> {
        let shared = self.shared.borrow();
        for binding in &shared.bindings {
            let view = binding.mode.split('.').next().unwrap_or_default();
            if !SPECIAL_MODES.contains(&view) && !shared.views.iter().any(|v| v == view) {
                return Err(anyhow!("ppm.bind: unknown mode \"{}\"", binding.mode));
            }
        }
        Ok(())
    }

    pub fn views(&self) -> Vec<String> {
        self.shared.borrow().views.clone()
    }

    /// The Lua table describing a view.
    pub fn view(&self, name: &str) -> Option<Table> {
        let views: Table = self.ppm().ok()?.get("views").ok()?;
        views.get(name).ok()
    }

    fn ppm(&self) -> mlua::Result<Table> {
        self.lua.globals().get("ppm")
    }

    pub fn new_table(&self) -> mlua::Result<Table> {
        self.lua.create_table()
    }

    pub fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.shared.borrow_mut().events)
    }

    pub fn set_filter(&self, filter: &str) {
        self.shared.borrow_mut().filter = filter.to_string();
    }

    /// Define the `ppm` global. No borrow of `shared` is held while Lua runs.
    fn install(&self, host: Host) -> mlua::Result<()> {
        let lua = &self.lua;
        let api = lua.create_table()?;
        api.set("views", lua.create_table()?)?;
        let settings = lua.create_table()?;
        settings.set("repos_root", "~/r")?;
        settings.set("orgs", lua.create_table()?)?;
        settings.set("projects", lua.create_table()?)?;
        api.set("settings", &settings)?;
        api.set("home", env::home_dir().map(|home| slashed(&home)))?;
        api.set("windows", cfg!(windows))?;
        let exe = env::current_exe().ok().map(|exe| slashed(&exe));
        api.set("exe", exe.unwrap_or_else(|| "ppm".into()))?;

        macro_rules! function {
            ($name:literal, |$lua:ident, $shared:ident, $args:tt : $ty:ty| $body:block) => {{
                let shared = self.shared.clone();
                let function = lua.create_function(move |$lua, $args: $ty| {
                    let $shared = &shared;
                    $body
                })?;
                api.set($name, function)?;
            }};
        }

        fn context(shared: &Rc<RefCell<Shared>>) -> Option<Table> {
            shared.borrow().context.clone()
        }
        // Programs that talk to the user need the UI out of the way.
        fn on_terminal(shared: &Rc<RefCell<Shared>>) -> mlua::Result<Option<Table>> {
            if !shared.borrow().terminal {
                return Err(error(
                    "needs the terminal: use it in an action, or bind with { terminal = true }",
                ));
            }
            Ok(context(shared))
        }
        fn push(shared: &Rc<RefCell<Shared>>, event: Event) {
            shared.borrow_mut().events.push(event);
        }

        // ---- configuration --------------------------------------------------
        let target = settings.clone();
        api.set(
            "setup",
            lua.create_function(move |_, spec: Table| {
                check_fields(&spec, &["repos_root", "orgs", "projects", "jira_db"])?;
                if let Some(root) = spec.get::<Option<String>>("repos_root")? {
                    target.set("repos_root", root)?;
                }
                if let Some(path) = spec.get::<Option<String>>("jira_db")? {
                    target.set("jira_db", path)?;
                }
                if let Some(orgs) = spec.get::<Option<Vec<String>>>("orgs")? {
                    target.set("orgs", orgs)?;
                }
                let projects = spec.get::<Option<BTreeMap<String, Vec<String>>>>("projects")?;
                let all: Table = target.get("projects")?;
                for (name, prefixes) in projects.unwrap_or_default() {
                    all.set(name, prefixes)?;
                }
                Ok(())
            })?,
        )?;

        // ---- actions and keys -----------------------------------------------
        function!("action", |_lua, shared, spec: Table| {
            let on: String = spec.get("on")?;
            let action = Rc::new(parse_action(&spec)?);
            shared.borrow_mut().actions.push((on, action));
            Ok(())
        });
        function!("provider", |_lua, shared, args: (String, Function)| {
            shared.borrow_mut().providers.push(args);
            Ok(())
        });
        function!("remove", |_lua, shared, args: (String, String)| {
            let (kind, path) = args;
            let path: Vec<char> = path.chars().collect();
            let actions = &mut shared.borrow_mut().actions;
            *actions = std::mem::take(actions)
                .into_iter()
                .filter_map(|(on, action)| {
                    if on != kind {
                        return Some((on, action));
                    }
                    prune(action, &path).map(|action| (on, action))
                })
                .collect();
            Ok(())
        });
        function!("clear", |_lua, shared, on: Option<String>| {
            let shared = &mut *shared.borrow_mut();
            let keep = |kind: &String| on.as_ref().is_some_and(|on| on != kind);
            shared.actions.retain(|(on, _)| keep(on));
            shared.providers.retain(|(on, _)| keep(on));
            Ok(())
        });
        function!(
            "bind",
            |_lua, shared, args: (Value, String, Value, Option<Table>)| {
                let (modes, key, target, options) = args;
                let modes: Vec<String> = match modes {
                    Value::String(mode) => vec![mode.to_str()?.to_string()],
                    Value::Table(modes) => modes.sequence_values().collect::<mlua::Result<_>>()?,
                    _ => return Err(error("expected a mode or a list of modes")),
                };
                if !keys::is_valid(&key) {
                    return Err(error(format!("unknown key \"{key}\"")));
                }
                if let Some(options) = &options {
                    check_fields(options, &["button", "help", "terminal", "pause", "quit"])?;
                }
                let target = parse_target(target, options.as_ref())?;
                let text = |name: &str| -> mlua::Result<Option<String>> {
                    let value = options.as_ref().map(|o| o.get::<Option<String>>(name));
                    Ok(value.transpose()?.flatten())
                };
                let (button, help) = (text("button")?, text("help")?);
                for mode in modes {
                    let bindings = &mut shared.borrow_mut().bindings;
                    let same = bindings.iter().position(|b| b.mode == mode && b.key == key);
                    match (&target, same) {
                        (Some(target), same) => {
                            let binding = Binding {
                                mode,
                                key: key.clone(),
                                target: target.clone(),
                                button: button.clone(),
                                help: help.clone(),
                            };
                            // Rebinding keeps the button where it was.
                            match same {
                                Some(i) => bindings[i] = binding,
                                None => bindings.push(binding),
                            }
                        }
                        (None, Some(i)) => {
                            bindings.remove(i);
                        }
                        (None, None) => {}
                    }
                }
                Ok(())
            }
        );

        // ---- views ----------------------------------------------------------
        {
            let shared = self.shared.clone();
            let views: Table = api.get("views")?;
            // `view:set(items)` and `view:refresh(id?)`, shared by every view.
            let methods = lua.create_table()?;
            let events = shared.clone();
            methods.set(
                "set",
                lua.create_function(move |_, (view, items): (Table, Table)| {
                    view.set("items", items)?;
                    push(&events, Event::Set(view.get("name")?));
                    Ok(())
                })?,
            )?;
            let events = shared.clone();
            methods.set(
                "refresh",
                lua.create_function(move |_, (view, id): (Table, Option<String>)| {
                    push(&events, Event::Refresh(view.get("name")?, id));
                    Ok(())
                })?,
            )?;
            let meta = lua.create_table()?;
            meta.set("__index", methods)?;
            api.set(
                "view",
                lua.create_function(move |_, (name, spec): (String, Table)| {
                    check_fields(
                        &spec,
                        &[
                            "load", "reload", "row", "detail", "open", "filter", "columns",
                            "split", "title", "after",
                        ],
                    )?;
                    if name.contains('.') || SPECIAL_MODES.contains(&name.as_str()) {
                        return Err(error(format!("\"{name}\" can't name a view")));
                    }
                    for required in ["load", "row"] {
                        if spec.get::<Option<Function>>(required)?.is_none() {
                            return Err(error(format!("a view needs a \"{required}\" function")));
                        }
                    }
                    spec.set("name", name.as_str())?;
                    spec.set("items", Vec::<Value>::new())?;
                    spec.set_metatable(Some(meta.clone()))?;
                    views.set(name.as_str(), &spec)?;
                    let order = &mut shared.borrow_mut().views;
                    if !order.contains(&name) {
                        order.push(name);
                    }
                    Ok(spec)
                })?,
            )?;
        }
        function!("show", |_lua, shared, args: (String, Option<String>)| {
            push(shared, Event::Show(args.0, args.1));
            Ok(())
        });
        function!("select", |_lua, shared, args: (String, String)| {
            push(shared, Event::Select(args.0, args.1));
            Ok(())
        });
        function!("filter", |_lua, shared, (): ()| {
            Ok(shared.borrow().filter.clone())
        });

        // ---- programs -------------------------------------------------------
        function!("run", |_lua, shared, argv: Vec<String>| {
            let context = on_terminal(shared)?;
            let (program, args) = argv.split_first().ok_or_else(|| error("empty command"))?;
            flush();
            match item_command(context.as_ref(), program).args(args).status() {
                Ok(status) => {
                    if !status.success() {
                        eprintln!("{program}: {status}");
                    }
                    Ok(status.success())
                }
                Err(e) => Err(error(format!("cannot run {program}: {e}"))),
            }
        });
        function!("sh", |_lua, shared, script: String| {
            let context = on_terminal(shared)?;
            flush();
            let status = shell(context.as_ref(), &script).status();
            Ok(status.map_err(|e| error(e.to_string()))?.success())
        });
        function!("prompt", |_lua, shared, label: String| {
            on_terminal(shared)?;
            eprint!("{label}");
            Ok(read_line())
        });
        function!("capture", |lua, shared, argv: Vec<String>| {
            let (program, args) = argv.split_first().ok_or_else(|| error("empty command"))?;
            let out = item_command(context(shared).as_ref(), program)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| error(format!("cannot run {program}: {e}")))?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(error(format!("{program}: {}", stderr.trim())));
            }
            lua.create_string(&out.stdout)
        });
        function!("try", |lua, shared, argv: Vec<String>| {
            let (program, args) = argv.split_first().ok_or_else(|| error("empty command"))?;
            let out = item_command(context(shared).as_ref(), program)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| error(format!("cannot run {program}: {e}")))?;
            Ok((
                out.status.success(),
                lua.create_string(&out.stdout)?,
                lua.create_string(&out.stderr)?,
            ))
        });
        let jobs = self.jobs.clone();
        let shared_jobs = self.shared.clone();
        api.set(
            "spawn",
            lua.create_function(
                move |_, (argv, callback, options): (Vec<String>, Function, Option<Table>)| {
                    let mut urgent = false;
                    let mut key = None;
                    let mut cwd = None;
                    if let Some(options) = options {
                        check_fields(&options, &["urgent", "key", "cwd"])?;
                        urgent = options.get::<Option<bool>>("urgent")?.unwrap_or(false);
                        key = options.get::<Option<String>>("key")?;
                        cwd = options.get::<Option<String>>("cwd")?;
                    }
                    let context = context(&shared_jobs);
                    let id = {
                        let shared = &mut *shared_jobs.borrow_mut();
                        shared.next_job += 1;
                        shared
                            .jobs
                            .insert(shared.next_job, (callback, context.clone()));
                        shared.next_job
                    };
                    let job = Job {
                        id,
                        key,
                        argv,
                        cwd: cwd.map_or_else(|| working_dir(context.as_ref()), PathBuf::from),
                        env: variables(context.as_ref()),
                    };
                    let replaced = jobs.push(job, urgent);
                    let shared = &mut *shared_jobs.borrow_mut();
                    for id in replaced {
                        shared.jobs.remove(&id);
                    }
                    Ok(())
                },
            )?,
        )?;

        // ---- data -----------------------------------------------------------
        let dirs = host.dirs;
        api.set(
            "dirs",
            lua.create_function(move |lua, ()| {
                let now = zoxide::now();
                let list = lua.create_table()?;
                for dir in &dirs {
                    let entry = lua.create_table()?;
                    entry.set("path", slashed(&dir.path))?;
                    entry.set("score", dir.score(now))?;
                    list.push(entry)?;
                }
                Ok(list)
            })?,
        )?;
        let store = host.store.clone();
        api.set(
            "pins",
            lua.create_function(move |_, ()| {
                let pins = store.pins().map_err(db_error)?;
                Ok(pins.iter().map(|p| slashed(p)).collect::<Vec<_>>())
            })?,
        )?;
        let store = host.store.clone();
        api.set(
            "toggle_pin",
            lua.create_function(move |_, path: String| {
                store.toggle_pin(Path::new(&path)).map_err(db_error)
            })?,
        )?;
        // Script values are namespaced, so they can't clobber ppm's own.
        let store = host.store.clone();
        api.set(
            "get",
            lua.create_function(move |_, key: String| {
                let value = store.get(&format!("user:{key}")).map_err(db_error)?;
                Ok(value.map(|(v, _)| v))
            })?,
        )?;
        let store = host.store;
        api.set(
            "set",
            lua.create_function(move |_, (key, value): (String, Option<String>)| {
                let key = format!("user:{key}");
                store
                    .set(&key, value.as_deref(), zoxide::now())
                    .map_err(db_error)
            })?,
        )?;
        function!(
            "find_repos",
            |_lua, _shared, args: (String, Option<usize>)| {
                let mut found = Vec::new();
                find_repos(&expand_home(&args.0), args.1.unwrap_or(3), &mut found);
                found.sort();
                Ok(found)
            }
        );
        function!("expand", |_lua, _shared, path: String| {
            Ok(slashed(&expand_home(&path)))
        });
        function!("is_dir", |_lua, _shared, path: String| {
            Ok(Path::new(&path).is_dir())
        });
        function!("walk", |_lua, _shared, args: (String, Option<usize>)| {
            Ok(walk(&expand_home(&args.0), args.1.unwrap_or(50_000)))
        });
        function!("getenv", |_lua, _shared, name: String| {
            Ok(env::var(name).ok())
        });
        function!("exists", |_lua, _shared, path: String| {
            Ok(Path::new(&path).exists())
        });
        function!("json", |lua, _shared, text: LuaString| {
            let value: serde_json::Value =
                serde_json::from_slice(&text.as_bytes()).map_err(|e| error(e.to_string()))?;
            // JSON null becomes nil, which Lua code can test for naturally.
            let options = SerializeOptions::new()
                .serialize_none_to_null(false)
                .serialize_unit_to_null(false);
            lua.to_value_with(&value, options)
        });
        function!("to_json", |lua, _shared, value: Value| {
            let value: serde_json::Value = lua.from_value(value)?;
            serde_json::to_string(&value).map_err(|e| error(e.to_string()))
        });
        function!("now", |_lua, _shared, (): ()| { Ok(zoxide::now()) });
        function!("parse_time", |_lua, _shared, text: String| {
            Ok(parse_utc(&text))
        });

        // ---- the UI ---------------------------------------------------------
        function!("command", |_lua, shared, name: String| {
            check_command(&name)?;
            push(shared, Event::Command(name));
            Ok(())
        });
        function!(
            "pager",
            |_lua, shared, args: (String, LuaString, Option<Table>)| {
                let (title, text, options) = args;
                let diff = options.map(|o| o.get::<Option<bool>>("diff")).transpose()?;
                let page = Page {
                    title,
                    text: text.to_string_lossy(),
                    diff: diff.flatten().unwrap_or(false),
                };
                push(shared, Event::Page(page));
                Ok(())
            }
        );
        function!("pick", |_lua, shared, spec: Table| {
            check_fields(&spec, &["title", "lines", "item", "enter"])?;
            let lines: Vec<LuaString> = spec.get("lines")?;
            let pick = Pick {
                title: spec.get::<Option<String>>("title")?.unwrap_or_default(),
                lines: lines.iter().map(LuaString::to_string_lossy).collect(),
                item: spec.get("item")?,
                enter: spec.get("enter")?,
            };
            push(shared, Event::Pick(pick));
            Ok(())
        });
        function!("copy", |_lua, shared, text: String| {
            push(shared, Event::Copy(text));
            Ok(())
        });
        function!("flash", |_lua, shared, text: String| {
            push(shared, Event::Flash(text));
            Ok(())
        });
        function!("message", |_lua, shared, parts: Variadic<String>| {
            push(shared, Event::Message(parts.join(" ")));
            Ok(())
        });
        function!("cd", |_lua, shared, path: String| {
            push(shared, Event::Cd(path.into()));
            Ok(())
        });
        function!("quit", |_lua, shared, (): ()| {
            push(shared, Event::Quit);
            Ok(())
        });

        // `print` must never reach stdout, which carries the chosen directory.
        let print = lua.create_function(|_, values: MultiValue| {
            let mut parts = Vec::new();
            for value in values {
                parts.push(value.to_string()?);
            }
            eprintln!("{}", parts.join("\t"));
            Ok(())
        })?;
        lua.globals().set("print", print)?;
        lua.globals().set("ppm", api)
    }

    /// Run `body` with `context` as the place commands run in. Nests safely.
    fn within<T>(&self, context: Option<Table>, body: impl FnOnce() -> T) -> T {
        let previous = std::mem::replace(&mut self.shared.borrow_mut().context, context);
        let result = body();
        self.shared.borrow_mut().context = previous;
        result
    }

    /// Call a view or binding function while the UI stays up.
    pub fn call(
        &self,
        function: &Function,
        context: Option<&Table>,
        args: impl mlua::IntoLuaMulti,
    ) -> mlua::Result<MultiValue> {
        self.within(context.cloned(), || function.call::<MultiValue>(args))
    }

    /// Call a key binding's function. Errors become messages.
    pub fn call_binding(&self, function: &Function, context: Option<&Table>) -> Outcome {
        let result = self.within(context.cloned(), || {
            function.call::<Value>(context.cloned())
        });
        match result {
            Ok(value) => Outcome {
                ok: value != Value::Boolean(false),
                pass: matches!(&value, Value::String(s) if s.to_string_lossy() == "pass"),
            },
            Err(e) => {
                self.report(&e);
                Outcome {
                    ok: false,
                    pass: false,
                }
            }
        }
    }

    pub fn report(&self, error: &mlua::Error) {
        let message = Event::Message(error.to_string());
        self.shared.borrow_mut().events.push(message);
    }

    /// Deliver finished programs to their callbacks. Returns whether any were.
    pub fn poll(&self) -> bool {
        let mut any = false;
        while let Some(finished) = self.jobs.finished() {
            let waiting = self.shared.borrow_mut().jobs.remove(&finished.id);
            let Some((callback, context)) = waiting else {
                continue;
            };
            any = true;
            let result = self.within(context, || {
                callback.call::<()>((
                    finished.ok,
                    self.lua.create_string(&finished.stdout)?,
                    self.lua.create_string(&finished.stderr)?,
                ))
            });
            if let Err(e) = result {
                self.report(&e);
            }
        }
        any
    }

    /// Whether any spawned program is still to report back.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        !self.shared.borrow().jobs.is_empty()
    }

    /// The entries to show for an item of `kind`. A later action replaces an
    /// earlier one with the same key.
    pub fn menu(&self, kind: &str, context: &Table) -> Vec<Rc<Action>> {
        let (mut candidates, providers) = {
            let shared = self.shared.borrow();
            let actions: Vec<_> = shared
                .actions
                .iter()
                .filter(|(on, _)| on == kind)
                .map(|(_, a)| a.clone())
                .collect();
            let providers: Vec<_> = shared
                .providers
                .iter()
                .filter(|(on, _)| on == kind)
                .map(|(_, f)| f.clone())
                .collect();
            (actions, providers)
        };
        let mut errors = Vec::new();
        let menu = self.within(Some(context.clone()), || {
            for provider in providers {
                let entries = provider.call::<Vec<Table>>(context).and_then(|entries| {
                    entries
                        .iter()
                        .map(parse_action)
                        .collect::<mlua::Result<Vec<_>>>()
                });
                match entries {
                    Ok(entries) => candidates.extend(entries.into_iter().map(Rc::new)),
                    Err(e) => errors.push(e),
                }
            }
            resolve(&candidates, context, &mut errors)
        });
        for e in errors {
            self.report(&e);
        }
        menu
    }

    /// Run on the terminal, with the UI suspended.
    pub fn run(&self, invocation: &Invocation) -> Outcome {
        let Invocation { action, context } = invocation;
        self.shared.borrow_mut().terminal = true;
        // `Ok(false)` is a failure that has already explained itself.
        let result: Result<bool, String> =
            self.within(Some(context.clone()), || match &action.run {
                Run::Shell(script) => match shell(Some(context), script).status() {
                    Ok(status) if status.success() => Ok(true),
                    Ok(status) => Err(status.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                // The menu descends into groups instead of running them.
                Run::Group(_) => Ok(true),
                Run::Lua(function) => function
                    .call::<Value>(context)
                    .map(|value| value != Value::Boolean(false))
                    .map_err(|e| e.to_string()),
            });
        self.shared.borrow_mut().terminal = false;
        flush();
        let ok = matches!(result, Ok(true));
        // Failures always pause, so their output isn't wiped by the redraw.
        if action.pause || !ok {
            let note = result.err().map_or(String::new(), |e| format!("{e}\n"));
            eprint!("\n{note}[press enter to return]");
            read_line();
        }
        if ok && action.quit {
            self.shared.borrow_mut().events.push(Event::Quit);
        }
        Outcome { ok, pass: false }
    }

    /// What `key` does in the first of `modes` that binds it.
    pub fn binding(&self, modes: &[&str], key: &str) -> Option<Binding> {
        let shared = self.shared.borrow();
        modes.iter().find_map(|mode| {
            let mut bindings = shared.bindings.iter();
            bindings.find(|b| b.mode == *mode && b.key == key).cloned()
        })
    }

    /// Every binding in effect for `modes`, in the order they were first made.
    pub fn bindings(&self, modes: &[&str]) -> Vec<Binding> {
        let shared = self.shared.borrow();
        let rank = |mode: &str| modes.iter().position(|m| *m == mode);
        shared
            .bindings
            .iter()
            .filter(|b| {
                rank(&b.mode).is_some_and(|own| {
                    // Hidden if an earlier mode binds the same key.
                    !shared
                        .bindings
                        .iter()
                        .any(|o| o.key == b.key && rank(&o.mode).is_some_and(|r| r < own))
                })
            })
            .cloned()
            .collect()
    }
}

pub fn config_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = var("XDG_CONFIG_HOME").or_else(|| Some(env::home_dir()?.join(".config")))?;
    Some(base.join("ppm"))
}

/// `plugins/*.luau` in name order, then `init.luau` so it has the last word.
fn user_files(config: &Path) -> Result<Vec<PathBuf>> {
    let plugins = config.join("plugins");
    let mut files = Vec::new();
    match fs::read_dir(&plugins) {
        Ok(entries) => {
            for entry in entries {
                let path = entry?.path();
                if path.extension().is_some_and(|e| e == "luau") && path.is_file() {
                    files.push(path);
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(e).with_context(|| format!("cannot read {}", plugins.display()));
        }
    }
    files.sort();
    let init = config.join("init.luau");
    if init.exists() {
        files.push(init);
    }
    Ok(files)
}

/// Write the starter `init.luau`, never replacing an existing file.
pub fn init(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::File::create_new(path)
        .and_then(|mut file| file.write_all(TEMPLATE.as_bytes()))
        .with_context(|| format!("cannot create {}", path.display()))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn host() -> Host {
        Host {
            store: Rc::new(Db::in_memory().unwrap()),
            dirs: Vec::new(),
        }
    }

    fn script() -> Script {
        Script::load(host(), None, None).unwrap()
    }

    fn item(script: &Script, fields: &[(&str, &str)]) -> Table {
        let table = script.new_table().unwrap();
        for (name, value) in fields {
            table.set(*name, *value).unwrap();
        }
        table
    }

    fn keys(script: &Script, kind: &str, context: &Table) -> String {
        let menu = script.menu(kind, context);
        menu.iter().map(|a| a.key.unwrap_or('-')).collect()
    }

    #[test]
    fn built_ins_register_views_and_menus() {
        let script = script();
        assert_eq!(
            script.views(),
            ["dirs", "repos", "prs", "sessions", "jobs", "jira"]
        );
        // `git pull` is hidden outside a repository.
        assert_eq!(keys(&script, "dir", &item(&script, &[])), "wgcxfsa");
        assert_eq!(keys(&script, "branch", &item(&script, &[])), "scl");
        assert_eq!(keys(&script, "repo", &item(&script, &[])), "cswp");
        script.exec(TEMPLATE, "init.luau").unwrap();
    }

    #[test]
    fn user_code_replaces_removes_and_generates() {
        let script = script();
        script
            .exec(
                r#"
                ppm.setup({ orgs = { "acme" }, projects = { foo = { "foo-" } } })
                assert(ppm.settings.orgs[1] == "acme")
                assert(ppm.settings.projects.foo[1] == "foo-")
                ppm.action({ on = "branch", key = "c", label = "mine", run = "true" })
                ppm.remove("branch", "l")
                ppm.provider("branch", function(ctx)
                  return { { label = "generated for " .. ctx.name, run = "true" } }
                end)
                "#,
                "test",
            )
            .unwrap();
        let context = item(&script, &[("name", "demo")]);
        let menu = script.menu("branch", &context);
        let labels: Vec<_> = menu.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(labels, ["switch to branch", "mine", "generated for demo"]);
        script.exec("ppm.clear()", "test").unwrap();
        assert_eq!(keys(&script, "repo", &context), "");
    }

    #[test]
    fn groups_merge_filter_and_lose_entries() {
        let script = script();
        script
            .exec(
                r#"
                ppm.clear()
                ppm.action({ on = "dir", key = "g", label = "git", actions = {
                  { key = "p", label = "pull", run = "true" },
                  { key = "r", label = "remote", actions = {
                    { key = "a", label = "add", run = "true" },
                    { key = "x", label = "hidden", run = "true", when = function() return false end },
                  } },
                } })
                -- The same group again adds to it and replaces by key.
                ppm.action({ on = "dir", key = "g", label = "Git", actions = {
                  { key = "p", label = "pull --rebase", run = "true" },
                  { key = "f", label = "fetch", run = "true" },
                } })
                ppm.action({ on = "dir", key = "e", label = "empty", actions = {} })
                "#,
                "test",
            )
            .unwrap();
        fn tree(actions: &[Rc<Action>]) -> String {
            let one = |a: &Rc<Action>| match a.children() {
                Some(children) => format!("{}[{}]", a.label, tree(children)),
                None => a.label.clone(),
            };
            actions.iter().map(one).collect::<Vec<_>>().join(",")
        }
        let menu = || tree(&script.menu("dir", &item(&script, &[])));
        assert_eq!(menu(), "Git[pull --rebase,remote[add],fetch]");
        script
            .exec(r#"ppm.remove("dir", "gra") ppm.remove("dir", "gf")"#, "t")
            .unwrap();
        assert_eq!(menu(), "Git[pull --rebase]");
        script.exec(r#"ppm.remove("dir", "g")"#, "t").unwrap();
        assert_eq!(menu(), "");
        let both = r#"ppm.action({ on = "dir", label = "x", run = "true", actions = {} })"#;
        assert!(script.exec(both, "t").is_err());
    }

    #[test]
    fn mistakes_are_reported() {
        let script = script();
        for code in [
            r#"ppm.action({ on = "dir", label = "x", run = "true", quti = true })"#,
            r#"ppm.action({ on = "dir", run = "true" })"#,
            r#"ppm.setup({ repo_root = "~" })"#,
            r#"ppm.view("x", { load = function() end })"#,
            r#"ppm.view("menu", { load = print, row = print })"#,
            r#"ppm.bind("dirs", "ctrl-x", "pinn")"#,
            r#"ppm.bind("dirs", "control-x", "quit")"#,
        ] {
            assert!(script.exec(code, "test").is_err(), "{code}");
        }
        script
            .exec(r#"ppm.bind("dirz", "x", "quit")"#, "t")
            .unwrap();
        assert!(script.check_modes().is_err());
        script
            .exec(
                r#"ppm.provider("dir", function() error("boom") end)"#,
                "test",
            )
            .unwrap();
        assert!(!script.menu("dir", &item(&script, &[])).is_empty());
        let events = script.events();
        assert!(matches!(&events[0], Event::Message(m) if m.contains("boom")));
    }

    #[test]
    fn narrower_modes_win() {
        let script = script();
        let command = |modes: &[&str], key| match script.binding(modes, key)?.target {
            Target::Command(name) => Some(name),
            _ => None,
        };
        script
            .exec(
                r#"ppm.bind("global", "f2", "quit")
                ppm.bind("repos", "f2", "view:dirs")
                ppm.bind("global", "ctrl-w", "entry:w")"#,
                "test",
            )
            .unwrap();
        assert_eq!(command(&["repos", "global"], "f2").unwrap(), "view:dirs");
        assert_eq!(command(&["dirs", "global"], "f2").unwrap(), "quit");
        assert_eq!(command(&["menu"], "f2"), None);
        let entry = script.binding(&["global"], "ctrl-w").unwrap().target;
        assert!(matches!(entry, Target::Entry(keys) if keys == "w"));
        let effective = script.bindings(&["repos", "global"]);
        assert_eq!(effective.iter().filter(|b| b.key == "f2").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn values_are_passed_as_data_not_code() {
        let script = script();
        let branch = "x;$(echo${IFS}pwned)";
        script
            .exec(
                r#"ppm.clear()
                ppm.action({ on = "branch", key = "a", label = "env",
                  run = function(ctx)
                    local out = ppm.capture({ "sh", "-c", 'printf %s "$PPM_BRANCH"' })
                    local arg = ppm.capture({ "printf", "%s", ctx.branch })
                    ppm.message(out .. "|" .. arg)
                  end })"#,
                "test",
            )
            .unwrap();
        let context = item(&script, &[("branch", branch)]);
        let action = script.menu("branch", &context)[0].clone();
        assert!(script.run(&Invocation { action, context }).ok);
        let expected = format!("{branch}|{branch}");
        let events = script.events();
        assert!(matches!(&events[0], Event::Message(m) if *m == expected));
    }

    #[cfg(unix)]
    #[test]
    fn spawn_calls_back_and_replaces_queued_work() {
        let script = script();
        script
            .exec(
                r#"ppm.spawn({ "printf", "hi" }, function(ok, out)
                  ppm.message(tostring(ok), out)
                end)
                ppm.spawn({ "ppm-no-such-program" }, function(ok, _, err)
                  ppm.message(tostring(ok), err)
                end)"#,
                "test",
            )
            .unwrap();
        let mut seen = Vec::new();
        while script.busy() {
            script.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for event in script.events() {
            if let Event::Message(m) = event {
                seen.push(m);
            }
        }
        seen.sort();
        assert_eq!(seen[1], "true hi");
        assert!(seen[0].starts_with("false cannot run"), "{seen:?}");
    }

    #[test]
    fn init_can_require_modules_beside_it() {
        let dir = env::temp_dir().join(format!("ppm-require-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("extra.luau"), "return { org = 'acme' }").unwrap();
        let init = dir.join("init.luau");
        let code = "local extra = require('./extra')\nppm.setup({ orgs = { extra.org } })\n\
                    ppm.set('org', ppm.settings.orgs[1])";
        fs::write(&init, code).unwrap();
        let host = host();
        let store = host.store.clone();
        Script::load(host, Some(&dir), None).unwrap();
        assert_eq!(store.get("user:org").unwrap().unwrap().0, "acme");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn plugins_load_in_order_before_init() {
        let dir = env::temp_dir().join(format!("ppm-plugins-{}", std::process::id()));
        fs::create_dir_all(dir.join("plugins")).unwrap();
        let view = |name: &str| {
            format!(
                "ppm.view('{name}', {{ load = print, row = print }})\n\
                 ppm.set('order', (ppm.get('order') or '') .. '{name} ')"
            )
        };
        fs::write(dir.join("plugins/b.luau"), view("second")).unwrap();
        fs::write(dir.join("plugins/a.luau"), view("first")).unwrap();
        fs::write(dir.join("plugins/notes.txt"), "not Lua").unwrap();
        let init = "ppm.set('order', ppm.get('order') .. 'init')\n\
                    ppm.bind('second', 'x', 'quit')";
        fs::write(dir.join("init.luau"), init).unwrap();
        let host = host();
        let store = host.store.clone();
        let script = Script::load(host, Some(&dir), None).unwrap();
        assert_eq!(
            script.views(),
            [
                "dirs", "repos", "prs", "sessions", "jobs", "jira", "first", "second"
            ]
        );
        let order = store.get("user:order").unwrap().unwrap().0;
        assert_eq!(order, "first second init");

        // A broken file is named, not skipped.
        fs::write(dir.join("plugins/c.luau"), "oops(").unwrap();
        let error = Script::load(self::host(), Some(&dir), None)
            .map(|_| ())
            .unwrap_err();
        assert!(error.to_string().contains("c.luau"), "{error}");
        fs::remove_dir_all(dir).unwrap();
    }

    /// The plugins the documentation shows.
    #[test]
    fn example_plugins_load() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
        let script = Script::load(host(), Some(&dir), None).unwrap();
        let views = script.views();
        for name in ["commits", "issues", "notes"] {
            assert!(views.iter().any(|v| v == name), "{views:?}");
        }
    }

    #[test]
    fn walks_a_tree_without_hidden_files() {
        let dir = env::temp_dir().join(format!("ppm-walk-{}", std::process::id()));
        for file in ["b", "a/deep/c", ".git/x", "node_modules/y", ".env"] {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        assert_eq!(walk(&dir, 10), ["b", "a/deep/c"]);
        assert_eq!(walk(&dir, 1), ["b"]);
        fs::remove_dir_all(dir).unwrap();
    }

    /// A shell string sees the item through the environment.
    #[test]
    fn shell_strings_run_in_the_platform_shell() {
        let script = script();
        let command = if cfg!(windows) {
            r#"if "%PPM_BRANCH%"=="my branch" (exit 0) else (exit 1)"#
        } else {
            r#"test "$PPM_BRANCH" = "my branch""#
        };
        let status = shell(Some(&item(&script, &[("branch", "my branch")])), command).status();
        assert!(status.unwrap().success());
    }

    #[test]
    fn parses_timestamps() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_utc("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_utc("2026-12-03T08:51:46Z"), Some(1_796_287_906));
        assert_eq!(parse_utc("garbage"), None);
    }
}
