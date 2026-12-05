# Getting started

## Install

```sh
uv tool install personal-project-manager   # or: pip install personal-project-manager
```

From a checkout, `cargo install --path .` does the same. Either installs a `ppm` command, on Linux,
macOS and Windows.

ppm uses `git`, and [`gh`](https://cli.github.com) for the `repos` and `prs` views. Some actions
start other programs: [bat](https://github.com/sharkdp/bat) to view files,
[LazyGit](https://github.com/jesseduffield/lazygit), [Yazi](https://yazi-rs.github.io), Claude Code,
Codex and Herdr.

## Change directory on exit

A program can't change the directory of your shell, so ppm prints the one you chose and a shell
function goes there.

=== "sh, bash, zsh"

    ```sh
    p() { local d; d="$(ppm "$@")" && [ -n "$d" ] && cd -- "$d"; }
    ```

=== "PowerShell"

    ```powershell
    function p { $d = ppm @args; if ($d) { Set-Location $d } }
    ```

Run `p`, type to narrow the list and press ++ctrl+o++ to land in the selected directory.

## Where the directories come from

ppm reads the zoxide database directly and never writes it. It also lists pins, the directories you
have acted on or changed to from ppm, and the clones below `repos_root` (`~/r` by default), so it is
usable without zoxide.

Its own state is in `~/.local/share/ppm/ppm.db`.

## Command line

```text
ppm [--db PATH] [--view NAME] [--lua-dir PATH] [--init-config] [--print-defaults] [FILTER...]
ppm --set-lua-dir PATH | --unset-lua-dir
```

| Argument | |
| --- | --- |
| `FILTER...` | start with this typed into the list |
| `--view NAME` | start in a view, one of yours included |
| `--db PATH` | read this zoxide database |
| `--init-config` | write a starter `~/.config/ppm/init.luau` |
| `--print-defaults` | print the built-in scripts |
| `--lua-dir PATH` | load the built-in scripts from disk |
