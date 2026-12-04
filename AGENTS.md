# Developing PPM

When developing or testing the built-in Luau scripts, launch PPM from the repository root with:

```bash
ppm --lua-dir ./lua
```

Restart PPM after editing scripts to load the changes from disk without rebuilding. From another working directory, pass the absolute path to the checkout's `lua` directory.

`ppm --set-lua-dir ./lua` remembers the directory for all later runs; `ppm --unset-lua-dir` forgets it.
