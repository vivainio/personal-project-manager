-- Types of the `ppm` global that the scripts run against, for luau-lsp and
-- editors. Nothing loads this file at run time.
--
-- `any` is left where the type depends on the view or the item's `kind`: items,
-- and the `ctx` of actions, views and key bindings. Each function that receives
-- one says which type it expects.

-- Text on screen ----------------------------------------------------------------

export type Span = {
  text: string?,
  fg: string?,
  bold: boolean?,
  dim: boolean?,
  match: boolean?,
  shorten: boolean?,
}
-- A string, a span, or a list of those.
export type Cell = any
export type Row = { id: string, filter: string?, item: any, cells: { Cell } }
export type Section = {
  id: string?,
  title: string?,
  lines: { Cell }?,
  columns: { any }?, -- widths: a number, "30%" or "fill"
  rows: { Row }?,
}

-- What is selected --------------------------------------------------------------

-- Items and the `ctx` of actions are plain tables. These are the fields the
-- built-ins give each `kind`.
-- Something to start a program in: a directory, or a repository's clone.
export type Place = { dir: string, name: string }
export type DirContext = { dir: string, name: string, root: string? }
export type DirItem = {
  id: string,
  kind: "dir",
  dir: string,
  name: string,
  path: string,
  is_repo_root: boolean,
  root: string?,
}
export type BranchContext = { kind: "branch", branch: string, root: string }
export type FileContext = {
  kind: "file",
  file: string,
  cwd: string,
  root: string,
  orig: string?,
  status: string?,
  dir: string?,
  name: string?,
}
export type RepoContext = {
  repo: string,
  name: string,
  project: string?,
  cloned: boolean,
  dir: string,
  cwd: string,
}
export type PrContext = RepoContext & { number: number }

-- Herdr, GitHub -----------------------------------------------------------------

export type HerdrPane = { terminal: string?, app: string?, sub_agents: { string }? }
export type HerdrTab = { id: string, name: string?, terminals: { HerdrPane } }
export type HerdrSpace = {
  id: string,
  name: string?,
  folder: string?,
  machine: string?,
  active: boolean?,
  tabs: { HerdrTab },
}

export type Author = { login: string }
-- A repository as `gh repo list` reports it.
export type GhRepo = {
  nameWithOwner: string,
  description: string?,
  url: string,
  isPrivate: boolean,
  isFork: boolean,
  isArchived: boolean,
  pushedAt: string?,
}
-- A pull request as `gh pr list` and `gh search prs` report it.
export type GhPr = {
  number: number,
  title: string,
  url: string,
  createdAt: string,
  author: Author?,
  isDraft: boolean?,
  repository: { nameWithOwner: string }?,
}
export type GhCheck = { conclusion: string?, state: string?, status: string?, name: string?, context: string? }

-- Claude Code and Codex sessions ------------------------------------------------

-- A session as `ppm --sessions` reports it.
export type Session = {
  tool: "claude" | "codex",
  id: string,
  path: string,
  dir: string,
  branch: string?,
  title: string,
  updated: number,
}
export type SessionItem = {
  id: string,
  kind: "session",
  tool: "claude" | "codex",
  file: string,
  dir: string,
  name: string,
  title: string,
  info: Session,
}
export type SessionDetail = { first: string?, prompts: { string }?, reply: string? }

-- Git ---------------------------------------------------------------------------

export type Change = { code: string, path: string, orig: string? }
export type Status = {
  head: string,
  upstream: string?,
  ahead: number,
  behind: number,
  stashes: number,
  changes: { Change },
}
export type RepoState = { root: string?, status: Status?, error: string? }

-- Data loaded in the background: exactly one of the fields is set.
export type FetchState = { loading: boolean?, data: any, error: string? }

-- The API -----------------------------------------------------------------------

export type Done = (ok: boolean, out: string, err: string) -> ()
export type SpawnOptions = { urgent: boolean?, key: string?, cwd: string? }

export type ActionSpec = {
  on: string?,
  key: string?,
  label: string,
  -- A shell string, or a function of the selected item.
  run: any,
  actions: { ActionSpec }?,
  when: ((ctx: any) -> boolean)?,
  pause: boolean?,
  quit: boolean?,
  inline: boolean?,
}

export type BindOptions = { button: string?, help: string?, terminal: boolean?, pause: boolean?, quit: boolean? }

export type ViewSpec = {
  load: (self: View) -> (),
  row: (item: any) -> { Cell },
  detail: ((item: any) -> { Section })?,
  filter: ((item: any) -> string)?,
  open: ((item: any) -> boolean)?,
  reload: ((self: View, item: any) -> ())?,
  after: ((self: View, item: any) -> ())?,
  columns: { any }?,
  split: number?,
  title: string?,
}

export type View = {
  name: string,
  title: string?,
  items: { any },
  reload: ((self: View, item: any) -> ())?,
  row: (item: any) -> { Cell },
  detail: ((item: any) -> { Section })?,
  set: (self: View, items: { any }) -> (),
  refresh: (self: View, id: string?) -> (),
}

export type Settings = { jira_db: string?, repos_root: string, orgs: { string }, projects: { [string]: { string } } }

-- `ppm.lib`. The comment on each group names the file that defines it.
export type ListSort = { key: string, label: string, value: ((item: any) -> string?)? }
export type ListOrder = { set: (items: { any }) -> (), pinned: (id: string) -> boolean }

export type Lib = {
  -- lib.luau
  tilde: (path: string) -> string,
  basename: (path: string) -> string,
  age: (time: number?) -> string,
  git: (dir: string, ...string) -> { string },
  parse_status: (raw: string) -> Status,
  root: (dir: string?) -> string?,
  states: { [string]: RepoState },
  status: (dir: string, options: SpawnOptions & { force: boolean? }, done: () -> ()) -> (),
  summary: (status: Status) -> { Span },
  slug_from_url: (url: string) -> string?,
  clones: { paths: { string }, by_slug: { [string]: { string } } },
  scan: (done: () -> ()) -> (),
  project_of: (name: string) -> string?,
  expected_path: (name: string) -> string,
  local_path: (repo: string) -> string?,
  repo_fields: (item: any, repo: string) -> any,
  lines: (text: string) -> { string },
  oneline: (text: string) -> string,
  fetch_json: (argv: { string }, options: SpawnOptions, done: (FetchState) -> ()) -> (),
  copy: (...string) -> (ctx: any) -> (),
  pin_marker: (pinned: boolean?) -> Span,
  pin_message: (pinned: boolean, label: string) -> (),
  list_order: (view: View, kind: string, sorts: { ListSort }) -> ListOrder,
  find_file: (ctx: { dir: string? }?) -> (),
  -- dirs.luau
  open_dir: (dir: string) -> (),
  repo_changed: (root: string) -> (),
  toggle_pin: (ctx: { dir: string? }?) -> (),
  show_log: (ctx: BranchContext?) -> (),
  show_diff: (ctx: FileContext?) -> (),
  switch_here: (ctx: BranchContext?) -> (),
  -- repos.luau
  toggle_forks: () -> (),
  show_pulls: (ctx: { repo: string? }?) -> (),
  -- prs.luau
  open_repo_prs: (ctx: DirContext, only_mine: boolean) -> (),
  open_my_prs: () -> (),
  -- sessions.luau
  show_sessions: (dir: string) -> (),
  -- jobs.luau
  pull: (ctx: { root: string }) -> (),
}

declare ppm: {
  lib: Lib,
  views: { [string]: View },
  settings: Settings,
  home: string?,
  windows: boolean,
  -- The running ppm program.
  exe: string,

  setup: (spec: { jira_db: string?, repos_root: string?, orgs: { string }?, projects: { [string]: { string } }? }) -> (),
  action: (spec: ActionSpec) -> (),
  provider: (on: string, entries: (ctx: any) -> { ActionSpec }) -> (),
  remove: (on: string, keys: string) -> (),
  clear: (on: string?) -> (),
  bind: (modes: string | { string }, key: string, target: any, options: (BindOptions | false)?) -> (),

  view: (name: string, spec: ViewSpec) -> View,
  show: (view: string, filter: string?) -> (),
  select: (view: string, id: string) -> (),
  filter: () -> string,

  run: (argv: { string }) -> boolean,
  sh: (script: string) -> boolean,
  prompt: (label: string) -> string?,
  capture: (argv: { string }) -> string,
  try: (argv: { string }) -> (boolean, string, string),
  spawn: (argv: { string }, done: Done, options: SpawnOptions?) -> (),

  dirs: () -> { { path: string, score: number } },
  pins: () -> { string },
  toggle_pin: (path: string) -> (),
  get: (key: string) -> string?,
  set: (key: string, value: string?) -> (),

  find_repos: (root: string, depth: number?) -> { string },
  expand: (path: string) -> string,
  is_dir: (path: string) -> boolean,
  exists: (path: string) -> boolean,
  walk: (dir: string, limit: number?) -> { string },
  getenv: (name: string) -> string?,
  json: (text: string) -> any,
  to_json: (value: any) -> string,
  now: () -> number,
  parse_time: (text: string) -> number?,

  command: (name: string) -> (),
  pager: (title: string, text: string, options: { diff: boolean? }?) -> (),
  pick: (spec: { title: string?, lines: { string }, item: (line: string) -> any, enter: string? }) -> (),
  copy: (text: string) -> (),
  flash: (text: string) -> (),
  message: (...string) -> (),
  cd: (path: string) -> (),
  quit: () -> (),

  -- Only in test runs: lua/tests/, run by `cargo test`.
  test: (name: string, body: () -> ()) -> (),
  run_entry: (kind: string, keys: string, ctx: { [string]: any }) -> (),
}
