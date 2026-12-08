# The ppm API

Types for all of it are in [`lua/ppm.d.luau`](https://github.com/vivainio/personal-project-manager/blob/main/lua/ppm.d.luau).

## Registering

| Function | |
| --- | --- |
| `ppm.view(name, spec)` | a [view](views.md) |
| `ppm.action(spec)` | a [menu entry](../actions.md) |
| `ppm.provider(kind, function(ctx))` | entries computed when the menu opens |
| `ppm.remove(kind, keys)`, `ppm.clear(kind?)` | drop entries |
| `ppm.bind(mode, key, target, options?)` | a [key binding](../key-bindings.md) |
| `ppm.setup{repos_root=, orgs=, projects=}` | settings, read back from `ppm.settings` |

## Programs

| Function | |
| --- | --- |
| `ppm.spawn(argv, done, {key=, urgent=, cwd=})` | run in the [background](../custom-views/background-data.md) |
| `ppm.capture(argv)` | run and wait; the output |
| `ppm.try(argv)` | run and wait; `ok, stdout, stderr` |
| `ppm.run(argv)`, `ppm.sh(script)` | use the terminal; whether it succeeded |
| `ppm.prompt(label)` | ask for a line |

`run`, `sh` and `prompt` need the terminal: use them in an action, or in a binding with
`terminal = true`.

## Data

| Function | |
| --- | --- |
| `ppm.json(text)`, `ppm.to_json(value)` | JSON |
| `ppm.dirs()` | zoxide's and ppm's directories `{path, score}`, best first |
| `ppm.pins()`, `ppm.toggle_pin(path)` | pins |
| `ppm.get(key)`, `ppm.set(key, value)` | strings kept across runs; `nil` deletes |

## Files and the system

| Function | |
| --- | --- |
| `ppm.exists(path)`, `ppm.is_dir(path)` | |
| `ppm.expand(path)` | expand `~` |
| `ppm.walk(dir, limit?)` | files below, without hidden ones and `node_modules` |
| `ppm.find_repos(root, depth?)` | git work trees; depth 3 by default |
| `ppm.getenv(name)` | an environment variable |
| `ppm.now()`, `ppm.parse_time(iso8601)` | seconds since 1970; UTC |
| `ppm.home`, `ppm.windows`, `ppm.exe` | home directory, whether on Windows, the running ppm |

## The screen

| Function | |
| --- | --- |
| `ppm.show(view, filter?)`, `ppm.select(view, id)` | move around |
| `ppm.filter()` | what is typed into the current list |
| `ppm.command(name)` | a [command](../key-bindings.md#targets) |
| `ppm.pick{title=, lines=, item=, enter=}` | fuzzy-pick a line; `item(line)` makes its item, `enter` names the menu entry to run |
| `ppm.pager(title, text, {diff=})` | full screen text |
| `ppm.flash(text)` | brief footer notice |
| `ppm.message(text)` | status line |
| `ppm.copy(text)` | clipboard |
| `ppm.cd(path)` | the directory to leave the shell in |
| `ppm.quit()` | leave |

## `ppm.lib`

Helpers shared by the built-in views, written in Luau.

| Function | |
| --- | --- |
| `lib.lines(text)`, `lib.oneline(text)` | split into lines; squeeze onto one |
| `lib.tilde(path)`, `lib.basename(path)` | shorten paths |
| `lib.age(time)` | `5m`, `3d`, `2y` |
| `lib.git(dir, ...)` | the argv of a git command that takes no optional locks |
| `lib.root(dir)` | the work tree containing `dir` |
| `lib.fetch_json(argv, options, done)` | `spawn` for JSON |
| `lib.find_file(ctx)` | the file picker, below `ctx.dir` |
| `lib.open_dir(dir)` | show a directory in `dirs` |
| `lib.copy(...)` | a binding that copies the first of these fields |

`require("@ppm/herdr")` is the module behind the built-in Herdr entries; see
[`lua/herdr.luau`](https://github.com/vivainio/personal-project-manager/blob/main/lua/herdr.luau).

`ppm.lib.list_order(view, kind, sorts)` adds a sort menu and pin actions to a view
whose rows have stable `id` values and use the given action `kind`. Each sort
option has a one-letter `key`, a `label`, and an optional `value(item)` callback
that returns the text to sort on. An option without a callback uses the incoming
order. Send loaded rows to the returned object's `set(items)` function and use
`ppm.lib.pin_marker(order.pinned(id))` to draw the shared star indicator.
