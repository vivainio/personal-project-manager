# Views

```luau
ppm.view(name, spec)  -- returns the view
```

A name can't contain `.` or be the name of a [mode](../key-bindings.md#modes) such as `list` or `menu`.

## The spec

| Field | |
| --- | --- |
| `load(view)` | required; called when the view is first shown |
| `row(item)` | required; the cells of a line |
| `detail(item)` | the sections about the selection |
| `filter(item)` | text the filter matches; default: the row's text |
| `open(item)` | ++enter++; return `false` for the default |
| `reload(view, item)` | ++ctrl+r++; default: `load` again |
| `after(view, ctx)` | after an action that had the terminal |
| `columns` | widths of the list columns: a number, `"30%"` or `"fill"` |
| `split` | width of the list in percent, 10 to 90; default 40 |
| `title` | tab label |

## The view object

| | |
| --- | --- |
| `view:set(items)` | replace the list |
| `view:refresh(id?)` | rebuild one row, or all, and the detail |
| `view.items` | the current items |
| `view.title` | tab label, applied at the next `set` |

## Items, cells and sections

An item is any table. `id`, else `dir`, identifies it; `kind` picks its actions.

A cell is a string, a span `{ text=, fg=, bold=, dim=, match=, shorten= }`, or a list of those.

A section is either text, `{ title=, lines = { cell, ... } }`, or a selectable list:

```luau
{ id = "...", title = "...", columns = { ... }, rows = {
  { id = "...", cells = { cell, ... }, item = { kind = "..." }, filter = "..." },
} }
```
