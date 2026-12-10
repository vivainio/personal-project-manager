--!strict
local support = require("./support")
local eq = support.eq

-- The lines or rows of the pull request section of `repo`.
local function pulls(repo: any): Section
  local detail = ppm.views.repos.detail :: (any) -> { Section }
  return detail(repo)[2]
end

local repo = {
  id = "me/demo",
  repo = "me/demo",
  name = "demo",
  cloned = false,
  dir = "/demo",
  info = { nameWithOwner = "me/demo", url = "u" },
}

ppm.test("pull requests load once", function()
  local fake = support.fake()
  local line = "gh pr list --repo me/demo --json number,title,author,url,createdAt"
  ppm.lib.show_pulls(repo)
  eq(pulls(repo).lines, { "loading…" })
  -- Asking again while loading starts nothing.
  ppm.lib.show_pulls(repo)
  eq(#fake.spawned, 1)
  fake.finish(line, true, "[]")
  eq(pulls(repo).lines, { { text = "none open", dim = true } })
end)

ppm.test("a failed load can be retried", function()
  local fake = support.fake()
  local line = "gh pr list --repo me/demo --json number,title,author,url,createdAt"
  ppm.lib.show_pulls(repo)
  fake.finish(line, false)
  eq(pulls(repo).lines, { { text = "boom", fg = "red" } })
  ppm.lib.show_pulls(repo)
  eq(#fake.spawned, 1)
end)

ppm.test("directory pull requests replace the personal list and ignore stale results", function()
  local fake = support.fake()
  local view = ppm.views.prs :: any
  local api = ppm :: any
  local shown: { string } = {}
  api.show = function(name: string, filter: string?)
    table.insert(shown, name .. ":" .. (filter or "unchanged"))
  end
  local cwd: string? = nil
  local spawn = api.spawn
  api.spawn = function(argv: { string }, done: (boolean, string, string) -> (), options: SpawnOptions)
    cwd = options.cwd
    spawn(argv, done)
  end
  ppm.lib.scan = function(done: () -> ())
    done()
  end
  view:load()
  local ctx = { dir = "/checkout/subdir", root = "/checkout" }
  ppm.run_entry("dir", "ra", ctx)
  eq(cwd, "/checkout")
  eq(shown, { "prs:" })
  fake.finish("gh search prs --author @me --state open --sort updated --limit 200 --json number,title,author,createdAt,url,isDraft,repository",
    false)
  eq(view.title, "prs · /checkout · all (fetching…)")
  fake.finish("gh pr list --state open --limit 200 --json number,title,author,createdAt,url,isDraft", true,
    '[{"number":42,"title":"Fix it","url":"https://github.com/me/demo/pull/42","createdAt":"2025-01-01T00:00:00Z"}]')
  eq(view.items[1].repo, "me/demo")
  eq(view.items[1].dir, "/checkout")
  ppm.run_entry("dir", "rm", ctx)
  eq(cwd, "/checkout")
  eq(#view.items, 0)
  fake.finish("gh pr list --state open --limit 200 --json number,title,author,createdAt,url,isDraft --author @me", true, "[]")
  eq(view.title, "prs · /checkout · mine")
  ppm.lib.open_my_prs()
  eq(shown, { "prs:", "prs:", "prs:" })
  eq(#view.items, 0)
end)

ppm.test("git pull reads the repository again", function()
  local fake = support.fake()
  local reloaded: { string } = {}
  local view = ppm.views.dirs :: any
  view.reload = function(_: View, ctx: { dir: string })
    table.insert(reloaded, ctx.dir)
  end
  ppm.lib.pull({ root = "/demo" })
  local job = fake.spawned[1]
  job.done(true, "Already up to date.", "")
  eq(reloaded, { "/demo" })
end)

ppm.test("jira reads the configured snapshot and keeps rows after a failed refresh", function()
  local fake = support.fake()
  ppm.setup({ jira_db = "/snapshots/team.db" })
  local view = ppm.views.jira :: any
  view:load()
  local job = fake.spawned[1]
  assert(job.line:find("zaira db query --format json --db /snapshots/team.db", 1, true))
  fake.finish(job.line, true, [[
    [{"id":"DEMO-1","key":"DEMO-1","summary":"Fix it","status":"Open",
      "assignee":null,"url":"https://jira.example/browse/DEMO-1","description":null}]
  ]])
  local issue = view.items[1]
  eq(view.filter(issue), "DEMO-1  Fix it Open ")
  eq(view.detail(issue)[2].lines, { "No description" })
  view:reload()
  local sync = fake.spawned[1].line
  assert(sync:find("zaira db sync --db /snapshots/team.db --name my-open-issues", 1, true))
  view:reload()
  eq(#fake.spawned, 1)
  fake.finish(sync, false)
  eq(#fake.spawned, 0)
  eq(view.title, "jira (failed)")
  eq(view.items[1].id, "DEMO-1")
end)

ppm.test("jira sorts stably and keeps pins above the selected sort", function()
  local fake = support.fake()
  local view = ppm.views.jira :: any
  local snapshot = [[
    [{"id":"Z-1","kind":"jira-issue","key":"Z-1","project":"Z","status":"Open"},
     {"id":"A-1","kind":"jira-issue","key":"A-1","project":"A","status":"Done"},
     {"id":"A-2","kind":"jira-issue","key":"A-2","project":"A","status":"Open"}]
  ]]
  local function ids(): { string }
    return { view.items[1].id, view.items[2].id, view.items[3].id }
  end

  view:load()
  fake.finish(fake.spawned[1].line, true, snapshot)
  eq(ids(), { "Z-1", "A-1", "A-2" })
  ppm.run_entry("jira-issue", "sp", view.items[1])
  eq(ids(), { "A-1", "A-2", "Z-1" })
  ppm.run_entry("jira-issue", "p", view.items[2])
  ppm.run_entry("jira-issue", "ss", view.items[1])
  eq(ids(), { "A-2", "A-1", "Z-1" })
  eq(ppm.get("view:jira:sort"), "s")
  eq(ppm.json(ppm.get("view:jira:pins") or "[]"), { "A-2" })

  view:reload()
  local sync = fake.spawned[1].line
  assert(sync:find("zaira db sync", 1, true))
  fake.finish(sync, true)
  assert(fake.spawned[1].line:find("zaira db query", 1, true))
  fake.finish(fake.spawned[1].line, true, snapshot)
  eq(ids(), { "A-2", "A-1", "Z-1" })
  ppm.run_entry("jira-issue", "p", view.items[1])
  eq(ids(), { "A-1", "Z-1", "A-2" })
end)

ppm.test("directory pin toggles reuse discovered rows", function()
  support.fake()
  local scans = 0
  local probes = 0
  local api = ppm :: any
  api.find_repos = function()
    scans += 1
    return { "/repo" }
  end
  api.dirs = function()
    return { { path = "/work", score = 1 } }
  end
  api.is_dir = function()
    probes += 1
    return true
  end
  api.exists = function(path: string)
    probes += 1
    return path == "/repo/.git"
  end
  local view = ppm.views.dirs :: any
  view:load()
  local initial_probes = probes
  local work = view.items[2]
  eq(work.dir, "/work")
  ppm.lib.toggle_pin(work)
  eq(view.items[1].dir, "/work")
  ppm.lib.toggle_pin(work)
  eq(view.items[1].dir, "/repo")
  eq(scans, 1)
  eq(probes, initial_probes)
end)
