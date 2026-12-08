# ppm

Terminal browser for your [zoxide](https://github.com/ajeetdsouza/zoxide) directories and their
git state, your GitHub repositories, your pull requests and your old AI sessions. Reads the zoxide database directly
(`db.txt`, or the older `db.zo`) and never writes it. It is a small windowing core in Rust; what it
shows and does is scripted in [Luau](https://luau.org).

**[The ppm book](https://vivainio.github.io/personal-project-manager/)** has the full guide, including how to
write views of your own.

ppm keeps its own state in `~/.local/share/ppm/ppm.db` (SQLite): pins, the directories you act on
or cd to (added to zoxide's ranking, and enough to be useful without zoxide), the GitHub list
cache and values scripts store with `ppm.set`.

```sh
uv tool install personal-project-manager   # or: pip install personal-project-manager
cargo install --path .                     # from a checkout
```

Either installs a `ppm` command, on Linux, macOS and Windows. It uses `git`, and `gh` for the `repos` and `prs` views.

Shell function that cds to the chosen directory:

```sh
p() { local d; d="$(ppm "$@")" && [ -n "$d" ] && cd -- "$d"; }
```

Or in PowerShell:

```powershell
function p { $d = ppm @args; if ($d) { Set-Location $d } }
```

`ppm [--db PATH] [--view NAME] [--lua-dir PATH] [--init-config] [--print-defaults] [FILTER...]`

`--lua-dir PATH` loads the built-in scripts from disk, such as the [`lua/`](lua) directory of a
checkout. `ppm --set-lua-dir PATH` remembers that for all later runs, and `ppm --unset-lua-dir` goes
back to the scripts compiled into ppm. If the remembered directory disappears, ppm asks for it again.

## Views

Every screen has the same layout: tabs, a filterable list on the left, and on the right sections
about the selected item. Click a tab, press `f1`-`f4`, or `^g` to cycle.

| View | List | Sections |
| --- | --- | --- |
| `dirs` | zoxide directories, pins and clones | status, branches, changed files |
| `repos` | your GitHub repositories, and where they are cloned | about, pull requests |
| `prs` | open pull requests you created, in any repository | about, checks, description |
| `sessions` | Claude Code and Codex sessions, latest first | session, prompts, last reply |
| `jira` | issues in the local zaira snapshot, recently updated first | status, assignee, description |

`repos` and `prs` use `gh`; this takes over the browsing parts of the Python
[personal-project-manager](https://github.com/vivainio/personal-project-manager).

* In `repos`, `enter` or `tab` loads the open pull requests, and again moves into them. `space`
  offers to show the local clone in `dirs`, or to clone. `^f` shows forks.
* In `repos` and `prs`, type `@name` to narrow to a project.
* Clones are found by their `origin` remote, up to three levels below `repos_root`, so there is
  nothing to register. `repos_root`, `orgs` and `projects` are set with `ppm.setup`.
* The repository list is cached and refreshed when older than a day, or with `^r`.

## Jira

Press `f6` or run `ppm --view jira` to browse the local zaira snapshot. Type to filter by
issue key, summary, status or assignee. Press `enter` to read the description full-screen
or `^y` to copy the issue URL. Use `^s` to sort by last updated, project or state.
Use `^t` to pin or unpin the selected issue. Matching pins stay at the top in pin
order. PPM remembers the sort and pins across launches.

PPM reads `zaira.db` under `${XDG_CACHE_HOME:-$HOME/.cache}/ppm` on Linux and
`%LOCALAPPDATA%/ppm` on Windows. Set `ppm.setup({ jira_db = "~/jira/zaira.db" })`
to use a different snapshot.

Press `^r` to fetch your open assigned issues from Jira and reload the snapshot.
Opening the tab reads the cached snapshot. Use `^r` to populate it the first time.

## AI sessions

`sessions` lists what Claude Code and Codex have saved in `~/.claude` and `~/.codex` (or
`CLAUDE_CONFIG_DIR` and `CODEX_HOME`). `enter` offers to resume a session in its directory, here or
in a Herdr tab, view its transcript, show the directory or copy the id. `a` in the menu of a
directory lists the sessions there and below. Subagents are left out.

Transcripts get large, so only the start and end of each file are read: of a long session you see
the first prompt and the latest ones. Viewing the transcript reads all of it. Claude Code deletes
old transcripts; its `cleanupPeriodDays` setting says after how long.

## Finding files

`enter` or `^f` on a directory (or `s` in its action menu) fuzzy-searches the files below it, best
match first. `enter` shows the file with [bat](https://github.com/sharkdp/bat); `space` shows what
else can be done with it, such as editing it in `$VISUAL` or `$EDITOR`, and `esc` closes. In a
repository ignored files are left out; elsewhere hidden files and `node_modules` are. The entries of
a file (also for changed files) are the actions with `on = "file"`.

## Pins

`^t` pins or unpins the selected item in the directory and Jira views. A star marks
each pin. Matching pins stay at the top in the order you added them. Unpin and pin
again to move one to the end.

## Keys

| Where | Keys |
| --- | --- |
| lists | type to fuzzy filter, `enter` open (in `dirs`, find a file), `tab` into the sections, `space` or `^a` actions, `esc` clear or back |
| sections | `j`/`k` move, `/` filter, `a` actions, `o` cd, `r` reload, `tab` next, `esc` back, `q` quit |
| directories | `^f` find a file below, `^t` pin |
| branches | `enter` log, `s` switch, `y` copy name |
| changed files | `enter` diff, `y` copy path |
| anywhere | arrows or `^n`/`^p` move, `^g` next view, `^o` cd, `^c` quit |

`^y` copies the directory (`dirs`) or URL (`repos`, `prs`), and `^r` reloads.

Filters use fzf syntax: `'exact`, `^prefix`, `suffix$`, `!exclude`, smart case. Results keep their
order. Space-separated terms work in section filters and in the words given on the command line; in
lists `space` opens the actions (`ppm.bind("list", "space", false)` makes it type instead).

List markers: branch, `●` changed files, `↑` ahead, `↓` behind.

## Mouse

Click to select, double-click to activate, right-click for the action menu (in a log or diff it
goes back), and scroll with the wheel. The tabs and the buttons at the bottom are clickable. While
ppm runs, most terminals need `shift` or `option` held to select text.

## Scripting

The views, actions and keys are the Luau files in [`lua/`](lua), also shown by
`ppm --print-defaults`. `~/.config/ppm/init.luau` runs after them and can add to, replace or remove
anything; `ppm --init-config` writes a starter with examples.

To keep views and actions in files of their own, put them in `~/.config/ppm/plugins/*.luau`. They
are loaded in name order after the built-ins and before `init.luau`, which therefore has the last
word. Each view gets a tab, in the order the views were defined. For example `plugins/notes.luau`:

```lua
local root = ppm.expand("~/notes")

ppm.view("notes", {
  load = function(view)
    ppm.spawn({ "find", ".", "-name", "*.md" }, function(_, out)
      local items = {}
      for path in out:gmatch("%./([^\n]+)") do
        -- A "file" item gets the file actions: view, edit, open, copy path.
        table.insert(items, { id = path, kind = "file", file = path, cwd = root })
      end
      view:set(items)
    end, { cwd = root })
  end,
  row = function(item) return { { text = item.file, match = true } } end,
  detail = function(item)
    local ok, text = ppm.try({ "head", "-n", "40", item.file })
    return { { title = item.file, lines = ok and ppm.lib.lines(text) or {} } }
  end,
  -- Without this, enter would try to cd.
  open = function()
    ppm.command("actions")
    return true
  end,
})
ppm.bind("global", "f6", "view:notes")
```

Command strings (`run = "..."`, `ppm.sh`) go to `sh`, or to `cmd` on Windows, where the variables
are written `%PPM_DIR%`; check `ppm.windows` to tell them apart. Quote them in both: names can contain
characters the shell would act on, and `cmd` is the easier one to trick, so prefer `ppm.run` with
arguments. Paths in scripts use `/` on every system.

Luau has no `io` library or `os.execute`; use the functions below. `require("./name")` loads a
module relative to the file asking, so shared code can sit outside `plugins/`.

### Actions

`space` (or `^a`) opens a menu of actions on the selection. Press an entry's key, or `/` to filter the entries
and `enter` to run one. The built-ins start Claude Code through Herdr.

Entries can be grouped, to any depth. A group's key (or `enter`, `→`) opens it and `esc` (or `←`,
backspace) goes back; filtering also finds entries inside groups. A group is an action with `actions`
instead of `run`:

```lua
ppm.action({ on = "dir", key = "g", label = "git", actions = {
  { key = "f", label = "fetch", run = "git fetch", pause = true },
  { key = "l", label = "log", run = "git log" },
} })
```

Declaring a group that already exists adds to it, replacing entries with the same key.
`ppm.remove("dir", "ct")` removes entry `t` of group `c`.

| Function | |
| --- | --- |
| `ppm.action{on=, key=, label=, run= or actions=, when=, pause=, quit=, inline=}` | add an entry; same key replaces |
| `ppm.provider(on, function(ctx) return {entries} end)` | entries computed when the menu opens |
| `ppm.remove(on, key)`, `ppm.clear(on?)` | drop entries |

`on` is the item's `kind`: `"dir"`, `"branch"`, `"file"`, `"repo"`, `"pr"`, `"session"`, or one of your own.
`key` is optional. `run` is a `sh` command or a function; returning `false` or raising an error
counts as failure. `when(ctx)` decides whether to show it. `pause` waits for enter; `quit` leaves
ppm on success. `inline` runs a function with the screen still up, for entries that only drive ppm.

`ctx` is the selected item's table: for example `dir`, `name`, `root`, `branch`, `file`, `repo`,
`url`, `cloned`, `number`. In a section it also has the fields of the list item it belongs to.
Commands run in `ctx.cwd` or `ctx.dir`, with `$PPM_DIR`, `$PPM_NAME`, `$PPM_ROOT`, `$PPM_BRANCH`,
`$PPM_REPO`, `$PPM_URL` and `$PPM_FILE`.

Branch names and the like can contain shell characters, so pass `ctx` values to programs as
arguments, or use the quoted variables; don't concatenate them into a `sh` script.

### Views

```lua
ppm.view("name", {
  load = function(view) ... view:set(items) end,   -- when first shown
  row = function(item) return { cell, ... } end,   -- one cell per column
  detail = function(item) return { section, ... } end,
  filter = function(item) return "text to match" end,  -- default: the row's text
  open = function(item) return true end,           -- enter; false for the default
  reload = function(view, item) ... end,           -- ^r; default: load again
  after = function(view, item) ... end,            -- after an action
  columns = { "fill", 4, "30%" }, split = 40,      -- list columns and width (%)
  title = "tab label",
})
```

* An item is any table; `id` (else `dir`) keeps the selection in place across updates, and `kind`
  picks its actions.
* A cell is a string, a span `{ text=, fg=, bold=, dim=, match=, shorten= }`, or a list of those.
  `match` highlights what the filter hit; `shorten` cuts from the left when a single column is
  too narrow.
* A section is `{ title=, lines = { cell, ... } }`, or a selectable list
  `{ id=, title=, columns=, rows = { { id=, cells=, item=, filter= }, ... } }`.
* `view:set(items)` replaces the list; `view:refresh(id?)` rebuilds rows and the detail, for data
  that arrives later. `view.items` holds the current items.
* `ppm.views.<name>` is the table above, so a built-in view's functions can be wrapped or replaced.

`row`, `detail` and the rest run while the screen is up: start slow things with `ppm.spawn` and
refresh when they finish.

### Programs and data

| Function | |
| --- | --- |
| `ppm.spawn(argv, function(ok, stdout, stderr), {key=, urgent=, cwd=})` | run in the background; a queued job with the same `key` is dropped |
| `ppm.capture(argv)`, `ppm.try(argv)` | run and wait: the output, or `ok, stdout, stderr` |
| `ppm.run(argv)`, `ppm.sh(script)`, `ppm.prompt(label)` | use the terminal (actions, or bindings with `terminal`) |
| `ppm.json(text)`, `ppm.to_json(value)` | JSON |
| `ppm.dirs()` | zoxide's and ppm's directories `{path, score}`, best first |
| `ppm.pins()`, `ppm.toggle_pin(path)` | pins |
| `ppm.get(key)`, `ppm.set(key, value)` | strings kept across runs; `nil` deletes |
| `ppm.find_repos(root, depth?)`, `ppm.walk(dir, limit?)`, `ppm.exists(path)`, `ppm.is_dir(path)`, `ppm.expand(path)` | files |
| `ppm.windows`, `ppm.exe`, `ppm.getenv(name)` | the system |
| `ppm.now()`, `ppm.parse_time(iso8601)` | seconds since 1970 |
| `ppm.show(view, filter?)`, `ppm.select(view, id)`, `ppm.filter()` | move around |
| `ppm.pick{title=, lines=, item=function(line), enter=}` | fuzzy-pick a line; its item gets the actions of its `kind`, and `enter` runs the entry with those keys |
| `ppm.copy(text)` | copy to the clipboard and briefly show the copied text |
| `ppm.flash(text)`, `ppm.message(text)`, `ppm.pager(title, text, {diff=})` | temporary footer flash, status line, full screen |
| `ppm.command(name)`, `ppm.cd(path)`, `ppm.quit()` | built-in commands, cd on exit, leave |
| `ppm.setup{repos_root=, orgs=, projects=}`, `ppm.settings` | settings |

`ppm.lib` (see [`lua/lib.luau`](lua/lib.luau)) has what the built-in views share: git status, clone
discovery, ages, path shortening.

### Binding keys

```lua
ppm.bind(mode, key, target, options)
```

* `mode` is one or a list of: a view (`dirs`, `repos`, `prs`, `sessions`, `jobs`, `jira`) for its list; `view.section`
  (`dirs.branches`, `dirs.changes`, `repos.pulls`); `list` or `sections` for all of either;
  `global` for both; `picker`, `pager`, `menu`, `menu_filter`, `section_filter`. The narrowest wins.
* `key` is a character, `enter`, `esc`, `tab`, `shift-tab`, `space`, arrows, `pageup`, `pagedown`,
  `home`, `end`, `f1`-`f12`, `ctrl-x`, `alt-x`, `doubleclick` or `rightclick`.
* `target` is a command, a function of `ctx`, `"entry:w"` (run that menu entry directly; `"entry:cb"` for one in a group) or `false`
  to unbind. A function returning `"pass"` lets a typed character through to the filter.
* `options`: `button` (footer button label), `help` (footer hint), and for functions `terminal`
  (suspend the UI, needed for `run`, `sh` and `prompt`), `pause` and `quit`.

Commands: `up` `down` `page_up` `page_down` `top` `bottom` `back` `quit` `confirm` `actions` `open`
`next_pane` `prev_pane` `filter` `clear_filter` `next_view` `reload` `cd`, and `view:<name>`.

## Coming from ppm 0.1

ppm 0.1 was a Python command line tool. This is a different program under the same name: it is
interactive, and none of the subcommands remain.

| 0.1 | Now |
| --- | --- |
| `ppm repos`, `ppm clone` | the `repos` view |
| `ppm pr <project>` | the `prs` view, then type `@project` |
| `ppm here` | not needed: clones are found by their `origin` remote under `repos_root` |
| `config.yaml` | `ppm.setup` in `init.luau`; the old file is not read |
| `ppm tickets`, `specs`, `memo`, `mv`, `projects`; switching `gh` accounts | gone |

Stay on the old version with `uv tool install personal-project-manager==0.1.0`. Its source is on
the [`attic`](https://github.com/vivainio/personal-project-manager/tree/attic) branch.

## License

MIT, see `LICENSE`. `src/zoxide.rs` is adapted from zoxide (MIT, see `LICENSE-zoxide`).
