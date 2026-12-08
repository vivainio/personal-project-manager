-- Helpers shared by the built-in views and actions, available as `ppm.lib`.
-- Your init.luau can use or replace any of them. Those that work on one view
-- are defined with it; `Lib` in ppm.d.luau lists them all.

-- Filled in below and by the files loaded after this one.
ppm.lib = {} :: any
local lib = ppm.lib

function lib.tilde(path)
  local home = ppm.home
  if home and path == home then
    return "~"
  end
  if home and path:sub(1, #home + 1) == home .. "/" then
    return "~" .. path:sub(#home + 1)
  end
  return path
end

function lib.basename(path)
  return path:match("([^/]+)/*$") or path
end

-- Compact age such as `5m`, `3d`, `2y`, from a time in seconds since 1970.
function lib.age(time)
  if not time then
    return ""
  end
  local secs = math.max(ppm.now() - time, 0)
  if secs < 3600 then
    return secs // 60 .. "m"
  elseif secs < 86400 then
    return secs // 3600 .. "h"
  elseif secs < 2592000 then
    return secs // 86400 .. "d"
  elseif secs < 31536000 then
    return secs // 2592000 .. "mo"
  end
  return secs // 31536000 .. "y"
end

-- Git --------------------------------------------------------------------------

-- Browsing must never take the index lock away from a real git command.
function lib.git(dir, ...)
  return { "git", "--no-optional-locks", "-C", dir, ... }
end

-- Parse `status --porcelain=v2 --branch --show-stash -z`.
function lib.parse_status(raw)
  local status: Status = { head = "", ahead = 0, behind = 0, stashes = 0, changes = {} }
  local records = string.split(raw, "\0")
  local i = 1
  while i <= #records do
    local kind, matched = records[i]:match("^(%S+) (.*)$")
    local rest = matched or ""
    i += 1
    if kind == "#" then
      local key, text = rest:match("^(%S+) (.*)$")
      local value = text or ""
      if key == "branch.head" then
        status.head = value
      elseif key == "branch.upstream" then
        status.upstream = value
      elseif key == "branch.ab" then
        local ahead, behind = value:match("^%+(%d+) %-(%d+)$")
        status.ahead, status.behind = tonumber(ahead) or 0, tonumber(behind) or 0
      elseif key == "stash" then
        status.stashes = tonumber(value) or 0
      end
    elseif kind == "?" then
      table.insert(status.changes, { code = "??", path = rest })
    elseif kind == "1" or kind == "2" or kind == "u" then
      -- Skip the fields in front of the path, which may itself contain spaces.
      local skip = if kind == "1" then 7 elseif kind == "2" then 8 else 9
      local code = rest:match("^(%S+)") or ""
      local path = rest
      for _ = 1, skip do
        path = path:match("^%S+ (.*)$") or ""
      end
      local change: Change = { code = (code:gsub("%.", " ")), path = path }
      -- Renames carry the original path as an extra record.
      if kind == "2" then
        change.orig = records[i]
        i += 1
      end
      table.insert(status.changes, change)
    end
  end
  return status
end

-- The work tree containing `dir`. `.git` is a file in linked worktrees.
function lib.root(dir)
  while dir and dir ~= "" do
    if ppm.exists(dir .. "/.git") then
      return dir
    end
    dir = dir:match("^(.*)/")
  end
  return nil
end

-- Repository-root status is nil until loaded, then {root, status} or {error}.
lib.states = {}
local waiting = {}

-- Load a repository root's git state in the background, then call `done`.
function lib.status(dir, options, done)
  if not ppm.exists(dir .. "/.git") then
    lib.states[dir] = nil
    return
  end
  if lib.states[dir] ~= nil and not options.force then
    return
  end
  local callbacks = waiting[dir]
  if callbacks then
    table.insert(callbacks, done)
    -- Already queued: only worth asking again to jump the queue.
    if not options.urgent then
      return
    end
  else
    callbacks = { done }
    waiting[dir] = callbacks
  end
  local function finish(state)
    if waiting[dir] ~= callbacks then
      return
    end
    waiting[dir] = nil
    lib.states[dir] = state
    for _, callback in callbacks do
      callback()
    end
  end
  local argv = lib.git(dir, "status", "--porcelain=v2", "--branch", "--show-stash", "-z")
  ppm.spawn(argv, function(ok, out, err)
    finish(if ok then { root = dir, status = lib.parse_status(out) } else { error = err })
  end, { key = "status:" .. dir, urgent = options.urgent, cwd = dir })
end

function lib.summary(status)
  local spans: { Span } = { { text = " " .. status.head, dim = true } }
  if #status.changes > 0 then
    table.insert(spans, { text = " ●" .. #status.changes, fg = "yellow" })
  end
  if status.ahead > 0 then
    table.insert(spans, { text = " ↑" .. status.ahead, fg = "green" })
  end
  if status.behind > 0 then
    table.insert(spans, { text = " ↓" .. status.behind, fg = "red" })
  end
  return spans
end

-- Clones of GitHub repositories ---------------------------------------------------

-- `owner/name`, lowercased, for a GitHub remote URL.
function lib.slug_from_url(url)
  url = url:gsub("%s+$", ""):gsub("/+$", ""):gsub("%.git$", "")
  local rest = url:match("^%a[%w+.-]*://(.*)$") or url
  rest = rest:match("^[^@/]*@(.*)$") or rest
  local host, path = rest:match("^([^:/]+)[:/](.*)$")
  -- Also matches SSH host aliases such as `github-work`.
  if not host or not host:find("github") then
    return nil
  end
  local owner, name = (path or ""):match("^([^/]+)/([^/]+)$")
  return if owner and name then (owner .. "/" .. name):lower() else nil
end

-- Every git work tree below repos_root, and those of each `owner/name`.
lib.clones = { paths = {}, by_slug = {} }
local scanning: { () -> () }? = nil

-- Find clones by their `origin` remote, so there is nothing to register.
function lib.scan(done)
  if scanning then
    table.insert(scanning, done)
    return
  end
  scanning = { done }
  local paths = ppm.find_repos(ppm.settings.repos_root)
  local found = {}
  local left = #paths
  local function finish()
    local by_slug = {}
    for _, path in paths do
      local slug = found[path]
      if slug then
        by_slug[slug] = by_slug[slug] or {}
        table.insert(by_slug[slug], path)
      end
    end
    lib.clones = { paths = paths, by_slug = by_slug }
    local callbacks: { () -> () } = scanning or {}
    scanning = nil
    for _, callback in callbacks do
      callback()
    end
  end
  if left == 0 then
    return finish()
  end
  for _, path in paths do
    ppm.spawn(lib.git(path, "config", "--get", "remote.origin.url"), function(ok, out)
      found[path] = ok and lib.slug_from_url(out) or nil
      left -= 1
      if left == 0 then
        finish()
      end
    end, { cwd = path })
  end
end

function lib.project_of(name)
  local names = {}
  for project in ppm.settings.projects do
    table.insert(names, project)
  end
  table.sort(names)
  for _, project in names do
    for _, prefix in ppm.settings.projects[project] do
      if name:sub(1, #prefix) == prefix then
        return project
      end
    end
  end
  return nil
end

-- Where a clone belongs: repos_root / project / name.
function lib.expected_path(name)
  local root = ppm.expand(ppm.settings.repos_root)
  local project = lib.project_of(name)
  return root .. (if project then "/" .. project else "") .. "/" .. name
end

-- The existing clone of `owner/name`, preferring the expected place.
function lib.local_path(repo)
  local paths = lib.clones.by_slug[repo:lower()]
  if not paths then
    return nil
  end
  local expected = lib.expected_path(lib.basename(repo))
  return table.find(paths, expected) and expected or paths[1]
end

-- Fields every item about a GitHub repository needs, for actions.
function lib.repo_fields(item, repo)
  local name = lib.basename(repo)
  local path = lib.local_path(repo)
  item.repo = repo
  item.name = name
  item.project = lib.project_of(name)
  item.cloned = path ~= nil
  item.dir = path or lib.expected_path(name)
  item.cwd = path or ppm.expand(ppm.settings.repos_root)
  return item
end

-- Text ----------------------------------------------------------------------------

-- Lines of `text`, for a section.
function lib.lines(text)
  return string.split((text:gsub("\r", "")), "\n")
end

-- One line of an error message.
function lib.oneline(text)
  return (text:gsub("%s+", " "))
end

-- Run `argv` in the background and hand `done` its parsed output or its error.
function lib.fetch_json(argv, options, done)
  ppm.spawn(argv, function(ok, out, err)
    done(if ok then { data = ppm.json(out) } else { error = lib.oneline(err) })
  end, options)
end

-- A key binding that copies the first of these fields the selection has.
function lib.copy(...)
  local fields = { ... }
  return function(ctx)
    for _, field in fields do
      if ctx and ctx[field] then
        ppm.copy(tostring(ctx[field]))
        return
      end
    end
  end
end

function lib.pin_marker(pinned: boolean?): Span
  return { text = if pinned then "* " else "", fg = "magenta", bold = true }
end

function lib.pin_message(pinned: boolean, label: string)
  ppm.message((if pinned then "pinned " else "unpinned ") .. label)
end

-- Sort a view's rows and keep its pinned IDs at the top, in pin order.
function lib.list_order(view: View, kind: string, sorts: { ListSort }): ListOrder
  local base = "view:" .. view.name
  local stored = ppm.get(base .. ":pins")
  local pins: { string } = if stored then ppm.json(stored) else {}
  local sort_key = ppm.get(base .. ":sort")
  local items: { any } = {}

  local function render()
    local ranks = {}
    for rank, id in pins do
      ranks[id] = rank
    end
    local sort = nil
    for _, option in sorts do
      if option.key == sort_key then
        sort = option.value
        break
      end
    end
    local rows: { { item: any, index: number, pin: number, value: string } } = {}
    for index, item in items do
      table.insert(rows, {
        item = item,
        index = index,
        pin = ranks[item.id] or math.huge,
        value = if sort then string.lower(sort(item) or "") else "",
      })
    end
    table.sort(rows, function(a, b)
      if a.pin ~= b.pin then
        return a.pin < b.pin
      elseif a.value ~= b.value then
        return a.value < b.value
      end
      return a.index < b.index
    end)
    local ordered = {}
    for index, row in rows do
      ordered[index] = row.item
    end
    view:set(ordered)
  end

  local entries = {}
  for _, option in sorts do
    table.insert(entries, {
      key = option.key,
      label = option.label,
      inline = true,
      run = function()
        sort_key = option.key
        ppm.set(base .. ":sort", sort_key)
        render()
        ppm.flash("Sorted by " .. option.label)
      end,
    })
  end
  ppm.action({ on = kind, key = "s", label = "sort by", actions = entries })
  ppm.bind(view.name, "ctrl-s", "entry:s", { button = "sort by" })
  local function toggle_pin(item)
    if not item then
      return
    end
    local index = table.find(pins, item.id)
    if index then
      table.remove(pins, index)
    else
      table.insert(pins, item.id)
    end
    ppm.set(base .. ":pins", ppm.to_json(pins))
    render()
    lib.pin_message(index == nil, item.key or item.id)
  end

  ppm.action({ on = kind, key = "p", label = "pin or unpin", inline = true, run = toggle_pin })
  ppm.bind(view.name, "ctrl-t", toggle_pin, { button = "pin", help = "^t pin" })

  return {
    set = function(next_items)
      items = next_items
      render()
    end,
    pinned = function(id)
      return table.find(pins, id) ~= nil
    end,
  }
end

-- Files ---------------------------------------------------------------------------

-- Fuzzy-find a file below the selected directory. In a repository, ignored
-- files are left out; elsewhere, hidden ones and node_modules are.
function lib.find_file(ctx)
  local dir = ctx and ctx.dir
  if not dir or not ppm.is_dir(dir) then
    ppm.message("no directory here")
    return
  end
  local function pick(lines)
    ppm.pick({
      title = lib.tilde(dir),
      lines = lines,
      enter = "v",
      item = function(path)
        return { kind = "file", file = path, dir = dir, cwd = dir, root = dir, name = lib.basename(dir) }
      end,
    })
  end
  if not lib.root(dir) then
    return pick(ppm.walk(dir))
  end
  ppm.message("listing files…")
  local argv = lib.git(dir, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
  ppm.spawn(argv, function(ok, out, err)
    if not ok then
      ppm.message(lib.oneline(err))
      return
    end
    local lines = {}
    for _, path in string.split(out, "\0") do
      if path ~= "" then
        table.insert(lines, path)
      end
    end
    pick(lines)
  end, { key = "files", urgent = true, cwd = dir })
end
