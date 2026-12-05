# Keys and mouse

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
lists `space` opens the actions ([unbinding](key-bindings.md) it with `ppm.bind("list", "space", false)` makes it type instead).

List markers: branch, `●` changed files, `↑` ahead, `↓` behind.

## Mouse

Click to select, double-click to activate, right-click for the action menu (in a log or diff it
goes back), and scroll with the wheel. The tabs and the buttons at the bottom are clickable. While
ppm runs, most terminals need `shift` or `option` held to select text.
