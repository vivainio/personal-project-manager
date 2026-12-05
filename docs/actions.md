# Actions

++space++ or ++ctrl+a++ opens a menu of actions on the selection. Press an entry's key, or ++slash++
to filter the entries and ++enter++ to run one.

## Add an entry

```luau
-- A shell command, run in the selected directory.
ppm.action({ on = "dir", key = "e", label = "helix", run = "hx ." })

-- A function of the selected item.
ppm.action({
  on = "branch",
  key = "d",
  label = "diff against main",
  pause = true,
  run = function(ctx)
    return ppm.run({ "git", "diff", "main..." .. ctx.branch })
  end,
})
```

| Field | |
| --- | --- |
| `on` | the `kind` of item: `"dir"`, `"branch"`, `"file"`, `"repo"`, `"pr"`, `"session"`, or [one of your own](custom-views/sections.md) |
| `key` | one character other than `/`; optional. The same key replaces the entry |
| `label` | text in the menu |
| `run` | a shell command, or a function; returning `false` or raising an error counts as failure |
| `actions` | entries of a group, instead of `run` |
| `when` | `function(ctx)` deciding whether to show the entry |
| `pause` | wait for ++enter++ before returning to ppm |
| `quit` | leave ppm if it succeeds |
| `inline` | run a function with the screen still up, for entries that only drive ppm |

An action normally gets the terminal: ppm steps aside, so editors and pagers work. An `inline` one
can't use `ppm.run`, `ppm.sh` or `ppm.prompt`.

## What an action gets

`ctx` is the table of the selected item: for example `dir`, `name`, `root`, `branch`, `file`, `repo`,
`url`, `cloned` and `number`. In a section it also has the fields of the list item it belongs to.

Commands run in `ctx.cwd`, else `ctx.dir`, with `$PPM_DIR`, `$PPM_NAME`, `$PPM_ROOT`, `$PPM_BRANCH`,
`$PPM_REPO`, `$PPM_URL` and `$PPM_FILE` set.

!!! warning "Pass values as arguments"

    Branch and file names are chosen by other people and can contain shell characters. Pass them to
    programs as arguments (`ppm.run({ "git", "log", ctx.branch })`), or use the quoted environment
    variables. Don't concatenate them into a shell command.

Command strings go to `sh`, or to `cmd` on Windows, where the variables are written `%PPM_DIR%`.
`ppm.windows` tells them apart.

## Groups

A group has `actions` instead of `run`, to any depth. Its key, ++enter++ or ++arrow-right++ opens it
and ++esc++ goes back. Filtering also finds entries inside groups.

```luau
ppm.action({ on = "dir", key = "g", label = "git", actions = {
  { key = "f", label = "fetch", run = "git fetch", pause = true },
  { key = "l", label = "log", run = "git log" },
} })
```

Declaring a group that already exists adds to it, replacing entries with the same key. The built-in
`dir` menu already uses ++g++ for LazyGit, so this replaces that entry with a group.

## Computed entries

A provider returns entries each time a menu opens, here one per `just` recipe:

```luau
ppm.provider("dir", function(ctx)
  local entries = {}
  local ok, out = ppm.try({ "just", "--summary" })
  if ok then
    for recipe in out:gmatch("%S+") do
      table.insert(entries, {
        label = "just " .. recipe,
        pause = true,
        run = function()
          return ppm.run({ "just", recipe })
        end,
      })
    end
  end
  return entries
end)
```

## Remove entries

```luau
ppm.remove("dir", "g")    -- one entry
ppm.remove("dir", "ct")   -- entry t of group c
ppm.clear("branch")       -- every entry of a kind
ppm.clear()               -- everything
```
