# Your first view

A view is a screen of its own, with a tab. Every view has the same layout: a filterable list on the
left, and on the right sections about the selected item. You supply the data and say how it looks.

```text
 dirs   repos   prs   sessions   jobs   notes
┌ 1/1 >  ────────────────────────┐┌ todo.md ───────────────────────────┐
│todo.md                         ││# Todo                              │
│                                ││                                    │
│                                ││- write docs                        │
└────────────────────────────────┘└────────────────────────────────────┘
```

## The file

Save this as `~/.config/ppm/plugins/notes.luau` and start ppm. Press ++f6++, or ++ctrl+g++ until you
reach the `notes` tab.

```luau
--8<-- "examples/plugins/notes.luau"
```

The preview runs `head`, so on Windows replace it with something that exists there.

## What the parts do

`ppm.view(name, spec)` registers the view. Only `load` and `row` are required.

### `load(view)`

Called the first time the view is shown. It hands the list over with `view:set(items)`, now or later.

An item is any table. Three fields mean something to ppm:

| Field | |
| --- | --- |
| `id` | keeps the selection in place across updates; `dir` is used if there is none |
| `kind` | picks which [actions](../actions.md) the menu shows |
| `dir` | where commands run (`cwd` wins), and where ++ctrl+o++ goes |

This view uses `kind = "file"`, so ++space++ already offers to view, edit, open or copy the file.
Give your items `kind = "dir"` to get the directory menu instead.

### `row(item)`

Returns the cells of one line, one per column. A cell is a string, a span, or a list of spans:

```luau
return {
  "plain text",
  { text = "coloured", fg = "yellow", bold = true },
  { { text = "two ", dim = true }, { text = "spans", match = true } },
}
```

| Span field | |
| --- | --- |
| `text` | what to show |
| `fg` | a colour name such as `"red"`, or `"#rrggbb"` |
| `bold`, `dim` | emphasis |
| `match` | highlight what the filter hit |
| `shorten` | cut from the left when a single column is too narrow, as paths want |

Columns are equally wide unless the view says otherwise:

```luau
columns = { "30%", "fill", 4 },   -- a percentage, the rest, four characters
split = 55,                       -- width of the list, in percent (default 40)
```

Typing filters the rows by their text. Define `filter(item)` to match something else, such as a
project name that isn't shown.

### `detail(item)`

Returns the sections on the right. A section here is `{ title = ..., lines = { ... } }`, with a cell
per line. [Sections you can select in](sections.md) have rows instead.

### `open(item)`

What ++enter++ does. Return `true` when it is handled. Without `open`, or when it returns `false`,
ppm moves into the first selectable section, or changes to the item's directory if there is none.

### Getting there

Each view gets a tab, in the order the views were defined. Bind a key with
`ppm.bind("global", "f6", "view:notes")`, or start in it with `ppm --view notes`.

## Keep it responsive

`load`, `row` and `detail` run while the screen is up, so the interface waits for them. Reading a
short local file is fine. Run anything slower [in the background](background-data.md).
