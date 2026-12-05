# Key bindings

```luau
ppm.bind(mode, key, target, options)
```

```luau
ppm.bind("dirs", "ctrl-w", "entry:w")          -- run a menu entry directly
ppm.bind("global", "ctrl-b", "view:repos")     -- a command
ppm.bind("dirs", "ctrl-e", function(ctx)       -- a function
  ppm.run({ "hx", ctx.dir })
end, { terminal = true, button = "edit" })
ppm.bind("list", "space", false)               -- unbind
```

## Modes

`mode` is a name or a list of names. The narrowest one that binds the key wins.

| Mode | Where |
| --- | --- |
| a view, such as `dirs` | that view's list |
| `view.section`, such as `dirs.branches` | one section of its detail pane |
| `list`, `sections` | every list, every section |
| `global` | both of the above |
| `picker`, `pager`, `menu`, `menu_filter`, `section_filter` | the overlays |

## Keys

A key is a character, `enter`, `esc`, `tab`, `shift-tab`, `space`, `backspace`, an arrow (`up`,
`down`, `left`, `right`), `pageup`, `pagedown`, `home`, `end`, `f1`-`f12`, `ctrl-x`, `alt-x`,
`doubleclick` or `rightclick`.

In lists, unbound characters type into the filter. In sections they are hotkeys.

## Targets

- A command: `up` `down` `page_up` `page_down` `top` `bottom` `back` `quit` `confirm` `actions` `open`
  `next_pane` `prev_pane` `filter` `clear_filter` `next_view` `reload` `cd`, or `view:<name>`.
- `"entry:w"` runs that menu entry; `"entry:cb"` one in a group.
- A function of `ctx`. Returning `"pass"` lets a typed character through to the filter.
- `false` unbinds.

## Options

| Option | |
| --- | --- |
| `button` | label of a clickable footer button |
| `help` | footer hint |
| `terminal` | suspend the screen, needed for `run`, `sh` and `prompt` |
| `pause` | wait for ++enter++ afterwards |
| `quit` | leave ppm on success |

++f1++ to ++f5++ switch to the built-in views, so ++f6++ onwards are free for yours.
