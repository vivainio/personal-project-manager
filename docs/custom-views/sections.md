# Sections you can select in

A section with `rows` instead of `lines` is a list of its own. ++tab++ moves into it, its rows can be
filtered with ++slash++, and they can have actions and keys that the list on the left doesn't.

This view lists your clones and, for the selected one, its latest commits. Save the whole file,
[`examples/plugins/commits.luau`](https://github.com/vivainio/personal-project-manager/blob/main/examples/plugins/commits.luau),
into `~/.config/ppm/plugins/` and press ++f7++.

## Load when first needed

`detail` asks for the commits of a repository the first time it is selected, shows `loading…`, and is
called again when they arrive.

```luau
--8<-- "examples/plugins/commits.luau:load"
```

`view:refresh(id)` rebuilds the row of that item, and the detail if it is selected.
`view:refresh()` does every row.

## Return rows

```luau
--8<-- "examples/plugins/commits.luau:detail"
```

A selectable section is:

| Field | |
| --- | --- |
| `id` | names the section for key bindings; defaults to `title` |
| `title` | heading |
| `columns` | widths, as for the list |
| `rows` | `{ id=, cells=, item=, filter= }` |

Set `id` when the title can change, such as one with a count in it. A row's `id` keeps it selected
when the section is rebuilt.

## Actions and keys of your own

`kind` is yours to invent. Actions declared `on` it make up the menu of those rows.

```luau
--8<-- "examples/plugins/commits.luau:actions"
```

`show` and `copy hash` are `inline` because they only drive ppm. `check out` runs git on the
terminal, so its output is visible if it fails.

The mode `commits.commits` is `<view>.<section id>`.

## What `ctx` contains

In a section, `ctx` is the list item with the row's `item` laid over it. A commit's `ctx` therefore
has `commit` and `root` from the row, and `dir` and `name` from the repository. Fields of the row win,
`kind` included.

If the row's kind has no actions, the menu of the list item is shown instead.

## After an action

When an action that had the terminal finishes, the detail is rebuilt and the view's
`after(view, ctx)` runs, if it has one. Use it to read again whatever the action may have changed.

++ctrl+r++, or ++r++ in a section, calls `reload(view, item)`. Without one, `load` runs again. This
example clears its cache first.
