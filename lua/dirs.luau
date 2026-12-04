-- The `dirs` view: zoxide directories, pins and clones, with their git state.

local lib = ppm.lib
local herdr = require("@ppm/herdr")
local view

local added = {} -- directories asked for that nothing else knows about
local branches = {} -- branches[dir] = list, once loaded
local pin_numbers = {}
local any_pins = false

-- Pins first, then Git roots, then other directories. Within each group,
-- zoxide entries keep their order and unseen clones follow them.
local function items()
  local list, other, seen = {}, {}, {}
  local function add(path, pinned)
    if not seen[path] and ppm.is_dir(path) then
      seen[path] = true
      local is_repo_root = ppm.exists(path .. "/.git")
      table.insert(if pinned or is_repo_root then list else other, {
        id = path,
        kind = "dir",
        dir = path,
        name = lib.basename(path),
        path = lib.tilde(path),
        is_repo_root = is_repo_root,
      })
      return true
    end
    return false
  end
  pin_numbers, any_pins = {}, false
  local number = 0
  for _, path in ppm.pins() do
    if add(path, true) then
      number += 1
      pin_numbers[path] = number
      any_pins = true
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
  for _, item in other do
    table.insert(list, item)
  end
  return list
end

local function refresh(dir)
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

local function load_branches(dir, root, urgent)
  local format = "%(HEAD)%00%(refname:short)%00%(committerdate:unix)%00%(upstream:track)%00%(contents:subject)"
  local argv = lib.git(root, "for-each-ref", "--sort=-committerdate", "--format=" .. format, "refs/heads/")
  ppm.spawn(argv, function(ok, out)
    local list = {}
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

local function row(item)
  local cell = {}
  if any_pins then
    local n = pin_numbers[item.dir]
    local mark = if not n then "  " elseif n <= 9 then n .. " " else "* "
    table.insert(cell, { text = mark, fg = "magenta", bold = true })
  end
  if item.is_repo_root then
    table.insert(cell, { text = item.name, bold = true })
    table.insert(cell, { text = "  " })
  end
  table.insert(cell, { text = item.path, dim = item.is_repo_root, match = true, shorten = true })
  local state = lib.states[item.dir]
  item.root = if item.is_repo_root then item.dir else lib.root(item.dir)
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

local function head_section(state)
  local status = state.status
  local line = { { text = status.head, bold = true } }
  if status.upstream then
    table.insert(line, "  → " .. status.upstream .. "  ↑" .. status.ahead .. " ↓" .. status.behind)
  else
    table.insert(line, { text = "  (no upstream)", dim = true })
  end
  if status.stashes > 0 then
    table.insert(line, { text = "  stash " .. status.stashes, fg = "magenta" })
  end
  return { title = lib.tilde(state.root), lines = { line } }
end

local function branch_section(dir, root)
  local rows = {}
  for _, b in branches[dir] or {} do
    local color = if b.current then "green" else nil
    table.insert(rows, {
      id = b.name,
      filter = b.name,
      item = { kind = "branch", branch = b.name, root = root },
      cells = {
        { { text = if b.current then "* " else "  ", fg = color }, { text = b.name, fg = color, match = true } },
        { text = lib.age(b.committed), dim = true },
        { text = b.track, fg = "yellow" },
        { text = b.subject, dim = true },
      },
    })
  end
  local title = if branches[dir] then "branches (" .. #rows .. ")" else "branches…"
  return { id = "branches", title = title, columns = { "35%", 4, 10, "fill" }, rows = rows }
end

local function change_section(root, status)
  local rows = {}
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
        },
      },
    })
  end
  local title = if #rows == 0 then "clean" else "dirty (" .. #rows .. ")"
  return { id = "changes", title = title, rows = rows }
end

local function detail(item)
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
  elseif state.error then
    return { { title = item.path, lines = { { text = lib.oneline(state.error), fg = "red" } } } }
  end
  if not branches[dir] then
    load_branches(dir, state.root, true)
  end
  return { head_section(state), branch_section(dir, state.root), change_section(state.root, state.status) }
end

-- Read the selected repository root again.
local function reload(_, ctx)
  if ctx and ctx.dir then
    local root = lib.root(ctx.dir)
    if root then
      lib.status(root, { force = true, urgent = true }, refresh(root))
      if branches[root] then
        load_branches(root, root, true)
      end
    end
  end
  view:set(items())
  load_statuses()
  herdr.refresh_workspaces()
end

view = ppm.view("dirs", {
  split = 40,
  load = function(self)
    self:set(items())
    load_statuses()
    herdr.refresh_workspaces()
  end,
  reload = reload,
  after = reload,
  row = row,
  filter = function(item)
    return item.path
  end,
  detail = detail,
  open = function(item)
    lib.find_file(item)
    return true
  end,
})

-- Switch to `dir` in this view, from anywhere.
function lib.open_dir(dir)
  added[dir] = true
  view:set(items())
  ppm.select("dirs", dir)
  ppm.show("dirs")
  lib.status(dir, { urgent = true }, refresh(dir))
end

function lib.toggle_pin(ctx)
  if not ctx or not ctx.dir then
    return
  end
  ppm.toggle_pin(ctx.dir)
  local pinned = table.find(ppm.pins(), ctx.dir) ~= nil
  view:set(items())
  ppm.message((if pinned then "pinned " else "unpinned ") .. lib.tilde(ctx.dir))
end

-- Open the action menu of pin `n`, but only before anything is typed.
function lib.pin_menu(n)
  return function()
    if ppm.filter() == "" then
      for path, number in pin_numbers do
        if number == n then
          ppm.select("dirs", path)
          ppm.command("actions")
          return true
        end
      end
    end
    return "pass"
  end
end
