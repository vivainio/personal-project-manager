--!strict
local support = require("./support")
local eq = support.eq

local session = { kind = "session", tool = "codex", id = "abc", dir = "/", name = "demo", title = "t" }

ppm.test("resume starts the tool that made the session", function()
  local fake = support.fake()
  ppm.run_entry("session", "r", session)
  local claude = table.clone(session)
  claude.tool = "claude"
  ppm.run_entry("session", "r", claude)
  eq(fake.ran, { "codex resume abc", "claude --resume abc" })
end)

ppm.test("a directory lists its sessions", function()
  local shown: { string } = {}
  local api = ppm :: any
  api.show = function(view: string, filter: string)
    table.insert(shown, view .. " " .. filter)
  end
  ppm.run_entry("dir", "a", { dir = "/my work", name = "my work" })
  eq(shown, { "sessions ^/my\\ work" })
end)

ppm.test("the list is read by ppm itself", function()
  local fake = support.fake()
  local view = ppm.views.sessions :: any
  view:load()
  local listing = ppm.to_json({ { tool = "claude", id = "abc", path = "/f", dir = "/demo", title = "t", updated = 0 } })
  fake.finish(ppm.exe .. " --sessions", true, listing)
  eq(#view.items, 1)
  eq(view.items[1].name, "demo")
end)
