# Data in the background

Calls to the network, and to anything else that takes a moment, belong in `ppm.spawn`. This view
lists the GitHub issues assigned to you. The file is
[`examples/plugins/issues.luau`](https://github.com/vivainio/personal-project-manager/blob/main/examples/plugins/issues.luau);
it needs a logged in `gh`, and ++f8++ opens it.

## `ppm.spawn`

```luau
ppm.spawn(argv, function(ok, stdout, stderr) ... end, { key = "...", urgent = true, cwd = dir })
```

The program runs without a shell and without the terminal. The callback runs later, when it is done.

| Option | |
| --- | --- |
| `key` | a job still queued with the same key is dropped, and its callback never runs |
| `urgent` | for what the user is looking at now |
| `cwd` | where to run it |

`ppm.lib.fetch_json(argv, options, done)` wraps it for programs that print JSON: `done` gets
`{ data = ... }` or `{ error = ... }`.

## Fill the list

Show that something is happening, and keep the old rows while it does. The tab label is
`view.title`, read each time the items are set.

```luau
--8<-- "examples/plugins/issues.luau:fetch"
```

JSON `null` becomes `nil`.

## Load the detail of one item

Moving down a list asks for many details in a row. With one `key` for all of them, only the latest
queued one is worth running. The price is that a dropped request never reports back, so `detail` asks
again for an item that is still loading.

```luau
--8<-- "examples/plugins/issues.luau:detail"
```

## Waiting is also possible

`ppm.capture(argv)` runs a program, waits, and returns its output, raising an error if it fails.
`ppm.try(argv)` returns `ok, stdout, stderr` instead. The screen doesn't respond meanwhile, so keep
them for quick local commands and for actions.

## Remember things between runs

`ppm.set(key, value)` and `ppm.get(key)` keep strings in ppm's database. Combine them with
`ppm.to_json` and `ppm.json` to show a cached list at once and refresh it behind:

```luau
local cached = ppm.get("issues")
if cached then
  view:set(ppm.json(cached))
end
-- later, with fresh items:
ppm.set("issues", ppm.to_json(items))
```
