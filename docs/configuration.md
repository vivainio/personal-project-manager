# Configuration and plugins

ppm runs its built-in scripts first and then yours, from `~/.config/ppm` (or
`$XDG_CONFIG_HOME/ppm`):

1. `plugins/*.luau`, in name order
2. `init.luau`, which therefore has the last word

```text
~/.config/ppm/
├── init.luau          settings and small changes
└── plugins/
    ├── commits.luau   one view or feature per file
    └── notes.luau
```

`ppm --init-config` writes a starter `init.luau` with commented examples. It never replaces an
existing file. Restart ppm after editing.

## Settings

```luau
ppm.setup({
  jira_db = "~/jira/zaira.db",         -- optional zaira snapshot override
  repos_root = "~/r",                  -- clones go to repos_root/<project>/<name>
  orgs = { "myorg" },                  -- listed in addition to your own repositories
  projects = { foo = { "foo-" } },     -- by repository name prefix
})
```

Clones are found by their `origin` remote, up to three levels below `repos_root`, so there is nothing
to register.

## The language

[Luau](https://luau.org) is Lua 5.1 with types, string interpolation, `+=`, `continue` and `if`
expressions. It has no `io` library or `os.execute`; use the [`ppm` functions](reference/api.md).

`require("./name")` loads a module relative to the file asking, so shared code can sit outside
`plugins/`. A module returns exactly one value.

Paths in scripts use `/` on every system.

## When something is wrong

A file that fails to load stops ppm from starting, and the message names the file. Misspelled fields
in `ppm.action`, `ppm.view`, `ppm.setup` and `ppm.bind` are errors, not ignored. An error in a function
that runs later is shown on the status line, and ppm carries on.

`print` writes to stderr, because stdout carries the chosen directory. To look at a value while the
screen is up, use `ppm.message(tostring(value))`.

## Type checking

The types of the API are in
[`lua/ppm.d.luau`](https://github.com/vivainio/personal-project-manager/blob/main/lua/ppm.d.luau). With a
checkout, [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp) can check your files:

```sh
luau-lsp analyze --definitions=@ppm=lua/ppm.d.luau ~/.config/ppm/init.luau ~/.config/ppm/plugins/*.luau
```
