# The built-in scripts

The views, actions and keys are the Luau files in
[`lua/`](https://github.com/vivainio/personal-project-manager/tree/main/lua). To work on them, launch
from the repository root with the scripts read from disk:

```sh
ppm --lua-dir ./lua
```

Restart ppm after editing; no rebuild is needed. `ppm --set-lua-dir ./lua` remembers the directory for
later runs and `ppm --unset-lua-dir` forgets it.

## Tests

Tests are `lua/tests/*_test.luau`, run by `cargo test` (only them: `cargo test lua_tests`). Declare a
case with `ppm.test("name", function() ... end)`. Each case runs in a fresh runtime with the
built-ins loaded. `require("./support")` gives `eq`, and `fake()`, which stands in for the programs
ppm would start. `ppm.run_entry(kind, keys, ctx)` chooses an action menu entry.

## Type checking

```sh
luau-lsp analyze --definitions=@ppm=lua/ppm.d.luau --base-luaurc=lua/.luaurc \
  $(ls lua/*.luau lua/tests/*.luau examples/plugins/*.luau | grep -v '\.d\.luau')
```
