# Developing PPM

When developing or testing the built-in Luau scripts, launch PPM from the repository root with:

```bash
ppm --lua-dir ./lua
```

Restart PPM after editing scripts to load the changes from disk without rebuilding. From another working directory, pass the absolute path to the checkout's `lua` directory.

## Testing and type checking the scripts

Tests are `lua/tests/*_test.luau`, run by `cargo test` (only them: `cargo test lua_tests`). Declare a
case with `ppm.test("name", function() ... end)`. Each case runs in a fresh runtime with the
built-ins loaded; `require("./support")` gives `eq` and `fake()`, which stands in for the programs
ppm would start. `ppm.run_entry(kind, keys, ctx)` chooses an action menu entry.

The scripts are `--!strict`, with the types of the `ppm` API in `lua/ppm.d.luau`; keep it up to date
with `src/script.rs`. Check them with [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp):

```bash
luau-lsp analyze --definitions=@ppm=lua/ppm.d.luau --base-luaurc=lua/.luaurc \
  $(ls lua/*.luau lua/tests/*.luau examples/plugins/*.luau | grep -v '\.d\.luau')
```

## Documentation

The book is `docs/`, built with Zensical (`docs/documentation.md`). It includes the plugins in
`examples/plugins/`. Keep it up to date when the `ppm` API changes.

## Remembering the directory

`ppm --set-lua-dir ./lua` remembers the directory for all later runs; `ppm --unset-lua-dir` forgets it.
