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
