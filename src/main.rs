mod app;
mod db;
mod fuzzy;
mod jobs;
mod keys;
#[cfg(test)]
mod lua_tests;
mod mouse;
mod script;
mod sessions;
mod ui;
mod view;
mod zoxide;

use std::io::{BufRead, IsTerminal as _, Stderr, Write, stderr, stdin, stdout};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use crate::app::App;
use crate::db::Db;
use crate::script::{Host, Script};

const USAGE: &str =
    "usage: ppm [--db PATH] [--view NAME] [--lua-dir PATH] [--init-config] [--print-defaults] [FILTER...]
       ppm --set-lua-dir PATH | --unset-lua-dir

Browse zoxide directories and their git state (view `dirs`), your GitHub
repositories (`repos`), pull requests (`prs`), old Claude Code and Codex
sessions (`sessions`), and Jira snapshots (`jira`). Ctrl-G switches. Ctrl-A opens
the action menu. Views, actions and keys are scripted in
~/.config/ppm/init.luau (--init-config writes a starter file) and
plugins/*.luau beside it. The directory
chosen with Ctrl-O (or `o`) is printed to stdout.
Use --lua-dir PATH to load the built-in scripts from disk, e.g. --lua-dir ./lua.
--set-lua-dir PATH remembers it for later runs, until --unset-lua-dir.

Shell function to cd into it:
  p() { local d; d=\"$(ppm \"$@\")\" && [ -n \"$d\" ] && cd -- \"$d\"; }";

/// Where `--set-lua-dir` is remembered in our database.
const LUA_DIR_KEY: &str = "ppm.lua_dir";

/// Remember the directory to load the built-in scripts from; `None` forgets it.
fn remember_lua_dir(dir: Option<&Path>) -> Result<()> {
    let dir = dir.map(script::check_lua_dir).transpose()?;
    let value = dir
        .as_deref()
        .map(|d| d.to_str().context("path is not valid UTF-8"))
        .transpose()?;
    let path = db::default_path().context("no place for a database")?;
    Db::open(&path)?.set(LUA_DIR_KEY, value, zoxide::now())?;
    match value {
        Some(dir) => println!("built-in scripts will be loaded from {dir}"),
        None => println!("built-in scripts will be the ones compiled into ppm"),
    }
    Ok(())
}

/// The remembered directory has lost its scripts: ask where they are now.
/// `None` means an empty answer, to stop using one.
fn ask_lua_dir(
    input: &mut impl BufRead,
    output: &mut impl Write,
    mut problem: anyhow::Error,
) -> Result<Option<PathBuf>> {
    loop {
        writeln!(output, "{problem}")?;
        write!(
            output,
            "new lua directory (enter to use the built-in scripts): "
        )?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            bail!("no lua directory given");
        }
        let answer = line.trim();
        if answer.is_empty() {
            return Ok(None);
        }
        // There is no shell here to expand `~`.
        let path = match (answer.strip_prefix("~/"), std::env::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => answer.into(),
        };
        match script::check_lua_dir(&path) {
            Ok(dir) => return Ok(Some(dir)),
            Err(e) => problem = e,
        }
    }
}

fn print_json(value: &impl serde::Serialize) -> Result<()> {
    serde_json::to_writer(stdout().lock(), value)?;
    Ok(())
}

type Tui = Terminal<CrosstermBackend<Stderr>>;

fn main() -> Result<()> {
    let mut db: Option<PathBuf> = None;
    let mut terms = Vec::new();
    let mut view: Option<String> = None;
    let mut lua_dir: Option<PathBuf> = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("ppm {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            // What the `sessions` view runs in the background.
            Some("--sessions") => return print_json(&sessions::list()?),
            Some(option @ ("--session" | "--transcript")) => {
                let tool = args.next().context("which tool?")?;
                let tool = sessions::Tool::parse(&tool.to_string_lossy())?;
                let path = PathBuf::from(args.next().context("which file?")?);
                if option == "--session" {
                    return print_json(&sessions::detail(tool, &path)?);
                }
                stdout().write_all(sessions::transcript(tool, &path)?.as_bytes())?;
                return Ok(());
            }
            Some("--print-defaults") => {
                for (name, code) in std::iter::once(script::HERDR_MODULE).chain(script::DEFAULTS) {
                    println!("-- ======== {name} ========\n{code}");
                }
                return Ok(());
            }
            Some("--init-config") => {
                let path = script::config_dir()
                    .context("cannot locate the config directory")?
                    .join("init.luau");
                script::init(&path)?;
                println!("wrote {}", path.display());
                return Ok(());
            }
            Some("--view") => {
                let name = args.next().context("--view needs a name")?;
                view = Some(name.to_string_lossy().into_owned());
            }
            Some("--db") => db = Some(args.next().context("--db needs a path")?.into()),
            Some("--lua-dir") => {
                lua_dir = Some(args.next().context("--lua-dir needs a path")?.into())
            }
            Some("--set-lua-dir") => {
                let dir = PathBuf::from(args.next().context("--set-lua-dir needs a path")?);
                return remember_lua_dir(Some(&dir));
            }
            Some("--unset-lua-dir") => return remember_lua_dir(None),
            Some(s) if s.starts_with('-') => bail!("unknown option {s}\n\n{USAGE}"),
            _ => terms.push(arg.to_string_lossy().into_owned()),
        }
    }
    let explicit = db.is_some();
    let db = db
        .or_else(zoxide::default_db_path)
        .context("cannot locate the zoxide database; pass --db PATH")?;
    // Without zoxide there are still our own history and clones to browse.
    let mut dirs = if explicit || db.exists() {
        zoxide::load(&db)?
    } else {
        Vec::new()
    };

    // Browsing still works if our own database doesn't; say why it is forgetful.
    let (store, store_problem) = match db::default_path().map(|path| Db::open(&path)) {
        Some(Ok(store)) => (store, None),
        Some(Err(e)) => (Db::in_memory()?, Some(format!("{e:#}"))),
        None => (Db::in_memory()?, Some("no place for a database".into())),
    };
    let store = Rc::new(store);
    store.merge_visits(&mut dirs)?;
    zoxide::sort(&mut dirs, zoxide::now());

    let config = script::config_dir();
    let host = Host {
        store: store.clone(),
        dirs,
    };
    // --lua-dir wins over the remembered directory, for this run only.
    let mut remembered = match lua_dir {
        Some(_) => None,
        None => store.get(LUA_DIR_KEY)?.map(|(dir, _)| PathBuf::from(dir)),
    };
    // Without someone to ask, loading fails and says how to forget it.
    if let Some(Err(problem)) = remembered.as_deref().map(script::check_lua_dir)
        && stdin().is_terminal()
    {
        // stderr, because stdout is for the chosen directory.
        remembered = ask_lua_dir(&mut stdin().lock(), &mut stderr(), problem)?;
        let value = remembered.as_deref().and_then(Path::to_str);
        store.set(LUA_DIR_KEY, value, zoxide::now())?;
    }
    let mut script = Script::load(
        host,
        config.as_deref(),
        lua_dir.or(remembered.clone()).as_deref(),
    );
    if let Some(dir) = remembered {
        script = script.with_context(|| {
            format!(
                "loading scripts with {} set by --set-lua-dir; --unset-lua-dir forgets it",
                dir.display()
            )
        });
    }
    let script = script?;
    // Earlier formats, which would otherwise be ignored without a word.
    let obsolete = config.and_then(|dir| {
        // config.yaml is from ppm 0.1, which was written in Python.
        let old = ["config.yaml", "config.toml", "init.lua"].map(|name| dir.join(name));
        old.into_iter().find(|p| p.exists())
    });

    // Everything on stdout goes to the terminal from here on, so that nothing a
    // script prints ends up in the directory name the shell is waiting for.
    let mut out = claim_stdout()?;

    let mut app = App::new(script, store.clone());
    app.start(view.as_deref(), terms.join(" "));
    if let Some(problem) = store_problem {
        app.message = Some(format!("nothing will be saved: {problem}"));
    }
    if let Some(path) = obsolete {
        app.message = Some(format!(
            "{} is no longer read; use init.luau",
            path.display()
        ));
    }
    // Ctrl-C during an action must stop the action, not ppm. A handler (rather
    // than ignoring the signal) is reset to the default in child processes.
    signal_hook::flag::register(
        signal_hook::consts::SIGINT,
        Arc::new(AtomicBool::new(false)),
    )?;
    // The UI goes to stderr so that stdout carries only the chosen directory.
    let mut terminal = setup()?;
    let result = run(&mut terminal, &mut app);
    restore();
    terminal.show_cursor()?;
    result?;

    if let Some(path) = app.chosen.take() {
        app.visit(&path);
        // Back to the platform's separators for the shell.
        let path: PathBuf = path.components().collect();
        writeln!(out, "{}", path.display())?;
    }
    Ok(())
}

/// Take the real stdout for ourselves and point file descriptor 1 at stderr.
#[cfg(unix)]
fn claim_stdout() -> Result<std::fs::File> {
    use std::os::fd::AsFd;
    // The duplicate is close-on-exec, so child processes can't reach it either.
    let real = std::io::stdout().as_fd().try_clone_to_owned()?;
    // SAFETY: both descriptors are open for the life of the process.
    if unsafe { libc::dup2(2, 1) } < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(real.into())
}

#[cfg(windows)]
fn claim_stdout() -> Result<std::fs::File> {
    use std::ffi::c_void;
    use std::os::windows::io::AsHandle;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetStdHandle(which: u32, handle: *mut c_void) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    // The duplicate isn't inheritable, so child processes can't reach it.
    let real = std::io::stdout().as_handle().try_clone_to_owned()?;
    // SAFETY: the standard error handle stays open for the life of the process.
    if unsafe { SetStdHandle(STD_OUTPUT_HANDLE, GetStdHandle(STD_ERROR_HANDLE)) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(real.into())
}

fn setup() -> Result<Tui> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        hook(info);
    }));
    enter()
}

/// Take over the screen with a terminal that will repaint everything.
///
/// `Terminal::clear` is avoided on purpose: it asks for the cursor position by
/// writing to stdout, which usually is a pipe here.
fn enter() -> Result<Tui> {
    enable_raw_mode()?;
    execute!(
        stderr(),
        EnterAlternateScreen,
        Clear(ClearType::All),
        EnableMouseCapture
    )?;
    Ok(Terminal::new(CrosstermBackend::new(stderr()))?)
}

fn restore() {
    let _ = disable_raw_mode();
    let _ = execute!(stderr(), DisableMouseCapture, LeaveAlternateScreen);
}

fn run(terminal: &mut Tui, app: &mut App) -> Result<()> {
    let mut redraw = true;
    while !app.quit {
        redraw |= app.poll();
        if redraw {
            terminal.draw(|frame| ui::draw(frame, app))?;
            redraw = false;
        }
        if let Some(invocation) = app.pending.take() {
            restore();
            terminal.show_cursor()?;
            let outcome = app.script.run(&invocation);
            *terminal = enter()?;
            app.finished(&invocation, outcome);
            redraw = true;
            continue;
        }
        if event::poll(Duration::from_millis(50))? {
            redraw |= match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    app.on_key(key);
                    true
                }
                // Pointer motion arrives constantly and mostly changes nothing.
                Event::Mouse(mouse) => app.on_mouse(mouse),
                _ => true,
            };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_until_the_directory_has_the_scripts() {
        let good = Path::new(env!("CARGO_MANIFEST_DIR")).join("lua");
        let ask = |input: String| {
            let mut output = Vec::new();
            let answer = ask_lua_dir(&mut input.as_bytes(), &mut output, anyhow::anyhow!("gone"));
            (answer, String::from_utf8(output).unwrap())
        };
        let (answer, output) = ask(format!("/no/such/dir\n{}\n", good.display()));
        assert_eq!(answer.unwrap(), Some(good));
        assert!(output.starts_with("gone\n"), "{output}");
        assert!(output.contains("no such script"), "{output}");
        assert_eq!(ask("\n".into()).0.unwrap(), None);
        assert!(ask(String::new()).0.is_err());
    }
}
