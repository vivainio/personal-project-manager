# Views

Every screen has the same layout: tabs, a filterable list on the left, and on the right sections
about the selected item. Click a tab, press `f1`-`f6`, or `^g` to cycle.

| View | List | Sections |
| --- | --- | --- |
| `dirs` | zoxide directories, pins and clones | status, branches, changed files |
| `repos` | your GitHub repositories, and where they are cloned | about, pull requests |
| `prs` | open pull requests you created, in any repository | about, checks, description |
| `sessions` | Claude Code and Codex sessions, latest first | session, prompts, last reply |
| `jobs` | git pulls started from ppm | output |
| `jira` | issues in the local zaira snapshot, recently updated first | status, assignee, description |

`repos` and `prs` use `gh`; this takes over the browsing parts of the Python
[personal-project-manager](https://github.com/vivainio/personal-project-manager).

* In `dirs`, select a directory inside a Git worktree and press `space`, then `o`.
  GitHub CLI looks up the current branch's pull request and opens it in your browser.
* In `repos`, `enter` or `tab` loads the open pull requests, and again moves into them. `space`
  offers to show the local clone in `dirs`, or to clone. `^f` shows forks.
* In `repos` and `prs`, type `@name` to narrow to a project.
* In `dirs`, press `space`, then `r`, then `a` for all open pull requests in the
  selected repository or `m` for the ones you authored. Press `F3` to see your open
  pull requests across repositories.
* Clones are found by their `origin` remote, up to three levels below `repos_root`, so there is
  nothing to register. `repos_root`, `orgs` and `projects` are set with `ppm.setup`.
* The repository list is cached and refreshed when older than a day, or with `^r`.

## Jira

Press `f6` or run `ppm --view jira` to browse the local zaira snapshot. Type to filter by
issue key, summary, status or assignee. Press `enter` to read the description full-screen
or `^y` to copy the issue URL. Use `^s` to sort by last updated, project or state.
Use `^t` to pin or unpin the selected issue. Matching pins stay at the top in pin
order. PPM remembers the sort and pins across launches.

PPM reads `zaira.db` under `${XDG_CACHE_HOME:-$HOME/.cache}/ppm` on Linux and
`%LOCALAPPDATA%/ppm` on Windows. Set `ppm.setup({ jira_db = "~/jira/zaira.db" })`
to use a different snapshot.

Press `^r` to fetch your open assigned issues from Jira and reload the snapshot.
Opening the tab reads the cached snapshot. Use `^r` to populate it the first time.

## AI sessions

`sessions` lists what Claude Code and Codex have saved in `~/.claude` and `~/.codex` (or
`CLAUDE_CONFIG_DIR` and `CODEX_HOME`). `enter` offers to resume a session in its directory, here or
in a Herdr tab, view its transcript, show the directory or copy the id. `a` in the menu of a
directory lists the sessions there and below. Subagents are left out.

Transcripts get large, so only the start and end of each file are read: of a long session you see
the first prompt and the latest ones. Viewing the transcript reads all of it. Claude Code deletes
old transcripts; its `cleanupPeriodDays` setting says after how long.

## Finding files

`enter` or `^f` on a directory (or `s` in its action menu) fuzzy-searches the files below it, best
match first. `enter` shows the file with [bat](https://github.com/sharkdp/bat); `space` shows what
else can be done with it, such as editing it in `$VISUAL` or `$EDITOR`, and `esc` closes. In a
repository ignored files are left out; elsewhere hidden files and `node_modules` are. The entries of
a file (also for changed files) are the actions with `on = "file"`.

## Pins

`^t` pins or unpins the selected item in the directory and Jira views. A star marks
each pin. Matching pins stay at the top in the order you added them. Unpin and pin
again to move one to the end.
