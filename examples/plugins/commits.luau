-- The `commits` view: your clones, and the latest commits of the selected one.

local lib = ppm.lib

type Commit = { hash: string, time: number?, author: string, subject: string }

local view: View
local log: { [string]: { Commit } } = {} -- by repository, once loaded

-- --8<-- [start:load]
local function load_log(dir: string)
  local argv = lib.git(dir, "log", "-n", "50", "--format=%h%x00%ct%x00%an%x00%s")
  ppm.spawn(argv, function(ok, out)
    local commits: { Commit } = {}
    for _, line in lib.lines(if ok then out else "") do
      local f = string.split(line, "\0")
      if #f == 4 then
        table.insert(commits, { hash = f[1], time = tonumber(f[2]), author = f[3], subject = f[4] })
      end
    end
    log[dir] = commits
    view:refresh(dir) -- rebuild the row and the detail of this item
  end, { key = "commits", urgent = true, cwd = dir })
end
-- --8<-- [end:load]

-- --8<-- [start:detail]
local function detail(item: any): { Section }
  local commits = log[item.dir]
  if not commits then
    load_log(item.dir)
    return { { title = item.name, lines = { "loading…" } } }
  end
  local rows: { Row } = {}
  for _, c in commits do
    table.insert(rows, {
      id = c.hash,
      filter = c.subject .. " " .. c.author,
      -- What actions and keys see when this row is selected.
      item = { kind = "commit", commit = c.hash, root = item.dir },
      cells = {
        { text = c.hash, fg = "yellow" },
        { text = lib.age(c.time), dim = true },
        { text = c.subject, match = true },
        { text = c.author, dim = true },
      },
    })
  end
  return {
    { title = lib.tilde(item.dir), lines = { #rows .. " latest commits" } },
    { id = "commits", title = "commits", columns = { 9, 4, "fill", "20%" } :: { any }, rows = rows },
  }
end
-- --8<-- [end:detail]

local function load(self: View)
  local items = {}
  for _, path in ppm.find_repos(ppm.settings.repos_root) do
    table.insert(items, { id = path, kind = "dir", dir = path, name = lib.basename(path) })
  end
  self:set(items)
end

view = ppm.view("commits", {
  split = 30,
  load = load,
  -- ^r: forget what was read, then list the repositories again.
  reload = function(self)
    log = {}
    load(self)
  end,
  row = function(item)
    return { { text = item.name, match = true } }
  end,
  detail = detail,
})

-- --8<-- [start:actions]
local function show(ctx: any)
  local text = ppm.capture(lib.git(ctx.root, "show", "--stat", "--patch", ctx.commit))
  ppm.pager("commit " .. ctx.commit, text, { diff = true })
end

ppm.action({ on = "commit", key = "s", label = "show", inline = true, run = show })
ppm.action({
  on = "commit",
  key = "y",
  label = "copy hash",
  inline = true,
  run = function(ctx)
    ppm.copy(ctx.commit)
  end,
})
ppm.action({
  on = "commit",
  key = "w",
  label = "check out",
  run = function(ctx)
    return ppm.run({ "git", "-C", ctx.root, "switch", "--detach", ctx.commit })
  end,
})

-- Keys for the `commits` section of the `commits` view.
ppm.bind("commits.commits", "enter", show, { button = "show", help = "enter show" })
ppm.bind("commits.commits", "doubleclick", show)
ppm.bind("global", "f7", "view:commits")
-- --8<-- [end:actions]
