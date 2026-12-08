-- The `dirs` view: zoxide directories, pins and clones, with their git state.

local lib = ppm.lib
local herdr = require("@ppm/herdr")
local view: View

local added: { [string]: boolean } = {} -- directories asked for that nothing else knows about
type Branch = { current: boolean, name: string, committed: number?, track: string, subject: string }
local branches: { [string]: { Branch } } = {} -- by directory, once loaded
local pinned_dirs: { [string]: boolean } = {}

local discovered: { DirItem } = {}
local by_path: { [string]: DirItem } = {}

local function directory(path: string): DirItem?
  local item = by_path[path]
  if not item and ppm.is_dir(path) then
    local is_repo_root = ppm.exists(path .. "/.git")
    item = {
      root = if is_repo_root then path else lib.root(path),
      id = path,
      kind = "dir",
      dir = path,
      name = lib.basename(path),
      path = lib.tilde(path),
      is_repo_root = is_repo_root,
    }
    by_path[path] = item
  end
  return item
end

local function discover()
  by_path, discovered = {}, {}
  local repos: { DirItem } = {}
  local other: { DirItem } = {}
  local function add(path: string)
    if by_path[path] then
      return
    end
    local item = directory(path)
    if item then
      table.insert(if item.is_repo_root then repos else other, item)
    end
  end
  for _, entry in ppm.dirs() do
    add(entry.path)
  end
  for _, path in ppm.find_repos(ppm.settings.repos_root) do
    add(path)
  end
  for path in added do
    add(path)
  end
  discovered = repos
  for _, item in other do
    table.insert(discovered, item)
  end
end

-- Reorder the discovered rows when pins change, without scanning repositories again.
local function items(pins: { string }): { DirItem }
  local list: { DirItem } = {}
  pinned_dirs = {}
  for _, path in pins do
    local item = directory(path)
    if item then
      pinned_dirs[path] = true
      table.insert(list, item)
    end
  end
  for _, item in discovered do
    if not pinned_dirs[item.dir] then
      table.insert(list, item)
    end
  end
  return list
end

local function refresh(dir: string)
  return function()
    view:refresh(dir)
  end
end

local function load_statuses()
  for _, item in view.items do
    if item.is_repo_root then
      lib.status(item.dir, {}, refresh(item.dir))
    end
  end
end

local function load_branches(dir: string, root: string, urgent: boolean?)
  local format = "%(HEAD)%00%(refname:short)%00%(committerdate:unix)%00%(upstream:track)%00%(contents:subject)"
  local argv = lib.git(root, "for-each-ref", "--sort=-committerdate", "--format=" .. format, "refs/heads/")
  ppm.spawn(argv, function(ok, out)
    local list: { Branch } = {}
    for _, line in lib.lines(if ok then out else "") do
      local f = string.split(line, "\0")
      if #f == 5 then
        table.insert(list, {
          current = f[1] == "*",
          name = f[2],
          committed = tonumber(f[3]),
          track = (f[4]:gsub("^%[(.*)%]$", "%1")),
          subject = f[5],
        })
      end
    end
    branches[dir] = list
    view:refresh(dir)
  end, { key = "branches:" .. dir, urgent = urgent, cwd = root })
end

local function row(item: DirItem): { Cell }
  local cell: { Span } = { lib.pin_marker(pinned_dirs[item.dir]) }
  if item.is_repo_root then
    table.insert(cell, { text = item.name, bold = true })
    table.insert(cell, { text = "  " })
  end
  table.insert(cell, { text = item.path, dim = item.is_repo_root, match = true, shorten = true })
  local state = lib.states[item.dir]
  if item.is_repo_root and state and state.status then
    for _, span in lib.summary(state.status) do
      table.insert(cell, span)
    end
  end
  if herdr.cached_space_for(item.dir, item.name) then
    table.insert(cell, { text = "  workspace", fg = "cyan" })
  end
  return { cell }
end

local function head_section(root: string, status: Status): Section
  local line: { Cell } = { { text = status.head, bold = true } }
  if status.upstream then
    table.insert(line, "  → " .. status.upstream .. "  ↑" .. status.ahead .. " ↓" .. status.behind)
  else
    table.insert(line, { text = "  (no upstream)", dim = true })
  end
  if status.stashes > 0 then
    table.insert(line, { text = "  stash " .. status.stashes, fg = "magenta" })
  end
  return { title = lib.tilde(root), lines = { line } }
end

local function branch_section(dir: string, root: string): Section
  local rows: { Row } = {}
  local list: { Branch } = branches[dir] or {}
  for _, b in list do
    local color = if b.current then "green" else nil
    table.insert(rows, {
      id = b.name,
      filter = b.name,
      item = { kind = "branch", branch = b.name, root = root },
      cells = {
        { { text = if b.current then "* " else "  ", fg = color }, { text = b.name, fg = color, match = true } } :: { Span },
        { text = lib.age(b.committed), dim = true },
        { text = b.track, fg = "yellow" },
        { text = b.subject, dim = true },
      },
    })
  end
  local columns: { any } = { "35%", 4, 10, "fill" }
  local title = if branches[dir] then "branches (" .. #rows .. ")" else "branches…"
  return { id = "branches", title = title, columns = columns, rows = rows }
end

local function change_section(root: string, status: Status): Section
  local rows: { Row } = {}
  for _, c in status.changes do
    local color = if c.code == "??" then "red" elseif c.code:sub(1, 1) == " " then "yellow" else "green"
    table.insert(rows, {
      id = c.path,
      filter = c.path,
      -- Paths in the status are relative to the repository root.
      item = { kind = "file", file = c.path, orig = c.orig, status = c.code, root = root, cwd = root },
      cells = {
        {
          { text = c.code .. " ", fg = color },
          { text = if c.orig then c.orig .. " → " .. c.path else c.path, match = true },
        } :: { Span },
      },
    })
  end
  local title = if #rows == 0 then "clean" else "dirty (" .. #rows .. ")"
  return { id = "changes", title = title, rows = rows }
end

local function detail(item: DirItem): { Section }
  local dir = item.dir
  if not item.is_repo_root then
    local root = lib.root(dir)
    local line = if root then "repository: " .. lib.tilde(root) else "not a git repository (^o to cd)"
    return { { title = item.path, lines = { line } } }
  end
  local state = lib.states[dir]
  if state == nil then
    lib.status(dir, { urgent = true }, refresh(dir))
    return { { title = item.path, lines = { "loading…" } } }
  end
  local root, status = state.root, state.status
  if not root or not status then
    return { { title = item.path, lines = { { text = lib.oneline(state.error or ""), fg = "red" } } } }
  end
  if not branches[dir] then
    load_branches(dir, root, true)
  end
  return { head_section(root, status), branch_section(dir, root), change_section(root, status) }
end

-- Read the selected repository root again.
local function reload(_: View, ctx: any)
  if ctx and ctx.dir then
    local root = lib.root(ctx.dir)
    if root then
      lib.status(root, { force = true, urgent = true }, refresh(root))
      if branches[root] then
        load_branches(root, root, true)
      end
    end
  end
  discover()
  view:set(items(ppm.pins()))
  load_statuses()
  herdr.refresh_workspaces()
end

view = ppm.view("dirs", {
  split = 40,
  load = function(self: View)
    discover()
    self:set(items(ppm.pins()))
    load_statuses()
    herdr.refresh_workspaces()
  end,
  reload = reload,
  after = reload,
  row = row,
  filter = function(item: DirItem)
    return item.path
  end,
  detail = detail,
  open = function(item: DirItem)
    lib.find_file(item)
    return true
  end,
})

herdr.on_workspaces_changed(function()
  view:refresh()
end)

-- Something outside this view changed the repository at `root`.
function lib.repo_changed(root)
  if view.reload then
    view.reload(view, { dir = root })
  end
end

-- Switch to `dir` in this view, from anywhere.
function lib.open_dir(dir)
  added[dir] = true
  discover()
  view:set(items(ppm.pins()))
  ppm.select("dirs", dir)
  ppm.show("dirs")
  lib.status(dir, { urgent = true }, refresh(dir))
end

function lib.toggle_pin(ctx)
  if not ctx or not ctx.dir then
    return
  end
  ppm.toggle_pin(ctx.dir)
  local pins = ppm.pins()
  local pinned = table.find(pins, ctx.dir) ~= nil
  view:set(items(pins))
  lib.pin_message(pinned, lib.tilde(ctx.dir))
end

-- Key bindings of the sections -------------------------------------------------

function lib.show_log(ctx)
  if not ctx or not ctx.branch then
    return
  end
  local text = ppm.capture(lib.git(ctx.root, "log", "-n", "200", "--date=short",
    "--format=%h %ad %an: %s%d", "refs/heads/" .. ctx.branch, "--"))
  ppm.pager("log " .. ctx.branch, text)
end

function lib.show_diff(ctx)
  if not ctx or not ctx.file then
    return
  end
  local function with(...: string)
    local argv = lib.git(ctx.root, ...)
    table.insert(argv, "--")
    table.insert(argv, ctx.file)
    if ctx.orig then
      table.insert(argv, ctx.orig)
    end
    return argv
  end
  local text: string
  if ctx.status == "??" then
    if ctx.file:sub(-1) == "/" then
      text = ppm.capture(with("ls-files", "--others", "--exclude-standard"))
    else
      -- `--no-index` exits 1 when the files differ, which is the normal case.
      local _, out = ppm.try(lib.git(ctx.root, "diff", "--no-ext-diff", "--no-index", "--", "/dev/null", ctx.file))
      text = out
    end
  else
    local ok, out = ppm.try(with("diff", "--no-ext-diff", "HEAD"))
    -- A repository without commits has no HEAD to compare with.
    text = ok and out or ppm.capture(with("diff", "--no-ext-diff", "--cached"))
  end
  ppm.pager("diff " .. ctx.file, text, { diff = true })
end

function lib.switch_here(ctx)
  if not ctx or not ctx.branch then
    return
  end
  local ok, _, err = ppm.try({ "git", "-C", ctx.root, "switch", "--no-guess", ctx.branch })
  ppm.message(if ok then "switched to " .. ctx.branch else lib.oneline(err))
  ppm.command("reload")
end
