--!strict
local support = require("./support")
local eq = support.eq
local lib = ppm.lib

ppm.test("paths", function()
  local home = ppm.home or ""
  eq(lib.tilde(home), "~")
  eq(lib.tilde(home .. "/x"), "~/x")
  eq(lib.tilde(home .. "x"), home .. "x")
  eq(lib.basename("/a/b/"), "b")
end)

ppm.test("ages are compact", function()
  local api = ppm :: any
  api.now = function()
    return 100000000
  end
  eq(lib.age(nil), "")
  eq(lib.age(100000000 - 120), "2m")
  eq(lib.age(100000000 - 3 * 86400), "3d")
  eq(lib.age(100000000 - 2 * 31536000), "2y")
end)

ppm.test("status is parsed", function()
  local raw = table.concat({
    "# branch.head main",
    "# branch.upstream origin/main",
    "# branch.ab +2 -1",
    "# stash 3",
    "1 .M N... 100644 100644 100644 aaa bbb with space",
    "2 R. N... 100644 100644 100644 aaa bbb R100 new",
    "old",
    "? untracked",
    "",
  }, "\0")
  local status = lib.parse_status(raw)
  eq(status.head, "main")
  eq(status.upstream, "origin/main")
  eq({ status.ahead, status.behind, status.stashes }, { 2, 1, 3 })
  eq(status.changes, {
    { code = " M", path = "with space" },
    { code = "R ", path = "new", orig = "old" },
    { code = "??", path = "untracked" },
  })
end)

ppm.test("GitHub remotes give a slug", function()
  eq(lib.slug_from_url("git@github.com:Me/Repo.git\n"), "me/repo")
  eq(lib.slug_from_url("https://github.com/me/repo/"), "me/repo")
  eq(lib.slug_from_url("ssh://git@github-work/me/repo"), "me/repo")
  eq(lib.slug_from_url("https://example.com/me/repo"), nil)
  eq(lib.slug_from_url("https://github.com/me"), nil)
end)

ppm.test("fetched JSON is data or an error", function()
  local fake = support.fake()
  local got: { any } = {}
  local function done(state: FetchState)
    table.insert(got, state)
  end
  lib.fetch_json({ "one" }, {}, done)
  lib.fetch_json({ "two" }, {}, done)
  fake.finish("one", true, "[1]")
  fake.finish("two", false)
  eq(got, { { data = { 1 } } :: any, { error = "boom" } })
end)
