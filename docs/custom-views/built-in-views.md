# Changing built-in views

`ppm.views.<name>` is the table a view was defined with. Your files run after the built-ins, so you
can wrap or replace its functions in `init.luau` or a plugin.

## Mark rows

The `dirs` list has one cell per row, a list of spans:

```luau
local row = ppm.views.dirs.row
ppm.views.dirs.row = function(item)
  local cells = row(item)
  if ppm.exists(item.dir .. "/Cargo.toml") then
    table.insert(cells[1], { text = "  rust", fg = "red" })
  end
  return cells
end
```

## Add a section

```luau
local detail = ppm.views.dirs.detail
ppm.views.dirs.detail = function(item)
  local sections = detail(item)
  local path = item.dir .. "/TODO.md"
  if ppm.exists(path) then
    local ok, out = ppm.try({ "head", "-n", "10", "--", path })
    if ok then
      table.insert(sections, { title = "todo", lines = ppm.lib.lines(out) })
    end
  end
  return sections
end
```

## Change what enter does

In `dirs`, ++enter++ finds a file. To open the action menu instead:

```luau
ppm.views.dirs.open = function()
  ppm.command("actions")
  return true
end
```

## Shared helpers

`ppm.lib` has what the built-in views use: git status, clone discovery, ages and path shortening. Its
functions can be replaced too. See
[`lua/lib.luau`](https://github.com/vivainio/personal-project-manager/blob/main/lua/lib.luau), or run
`ppm --print-defaults` for all the built-in scripts.

## Move around between views

```luau
ppm.show("dirs")                      -- switch to a view
ppm.show("sessions", "^~/r/myrepo")   -- with this typed into its filter
ppm.select("dirs", path)              -- select an item by id
```
