--!strict
local support = require("./support")
local herdr = require("@ppm/herdr")
local eq = support.eq

local demo = { kind = "dir", dir = "/demo", name = "demo" }
local other = { kind = "dir", dir = "/other", name = "other" }
local claude = [=[--name demo --folder /demo --argv ["claude"]]=]
local new_other = [=[herdr-app do space.new --name other --folder /other --argv ["claude"]]=]
local select_demo = "herdr-app do space.select --id s1"

-- One space, for /demo.
local function setup(): (support.Fake, string)
  local fake = support.fake()
  local listing = ppm.to_json({
    spaces = {
      {
        id = "s1",
        name = "demo",
        folder = "/demo",
        active = true,
        tabs = { { id = "t1", terminals = { { terminal = "x" } } } },
      },
    },
  })
  local api = ppm :: any
  api.capture = function()
    return listing
  end
  return fake, listing
end

ppm.test("claude menu entries", function()
  local fake = setup()
  ppm.run_entry("dir", "cc", demo)
  eq(fake.ran[#fake.ran], "herdr-app do space.new " .. claude)
  ppm.run_entry("dir", "ct", demo)
  eq(fake.ran[#fake.ran], "herdr-app do tab.new " .. claude)
  ppm.run_entry("dir", "cb", demo)
  eq(fake.ran[#fake.ran], "herdr-app do tab.new --space s1 " .. claude .. " --task fix it --focus false")
  ppm.run_entry("dir", "cb", other)
  eq(
    fake.ran[#fake.ran],
    [=[herdr-app do space.new --name other --folder /other --argv ["claude"] --task fix it --focus false]=]
  )
end)

ppm.test("lazygit opens a tab in the directory's space", function()
  local fake = setup()
  herdr.open_lazygit(demo)
  eq(fake.ran, { [=[herdr-app do tab.new --space s1 --name lazygit --folder /demo --argv ["lazygit"]]=] })
end)

ppm.test("switching looks the space up, one switch at a time", function()
  local fake, listing = setup()
  herdr.switch_workspace(demo)
  herdr.switch_workspace(demo)
  eq(fake.flashed, { "Herdr workspace switch already running" })
  fake.finish("herdr-app ls", true, listing)
  fake.finish(select_demo, true)
  eq(#fake.spawned, 0)
end)

ppm.test("a cached space that has gone is looked up again, once", function()
  local fake, listing = setup()
  herdr.refresh_workspaces()
  fake.finish("herdr-app ls", true, listing)
  herdr.switch_workspace(demo)
  fake.finish(select_demo, false)
  fake.finish("herdr-app ls", true, listing)
  fake.finish(select_demo, false)
  eq(fake.flashed, { "Herdr workspace switch failed: boom" })
  eq(#fake.spawned, 0)
end)

ppm.test("without a space one is made, and the cache refreshed", function()
  local fake, listing = setup()
  herdr.switch_workspace(other)
  fake.finish("herdr-app ls", true, listing)
  fake.finish(new_other, true)
  fake.finish("herdr-app ls", true, listing)
  eq(#fake.spawned, 0)
end)

ppm.test("a failed lookup ends the switch", function()
  local fake = setup()
  herdr.switch_workspace(other)
  fake.finish("herdr-app ls", false)
  eq(fake.flashed, { "Herdr workspace lookup failed: boom" })
  herdr.switch_workspace(other)
  eq(#fake.spawned, 1)
end)

-- On WSL the program is `herdr-app.exe`; both ways of finding out must agree.
local function no_linux_app(): support.Fake
  local fake = setup()
  local api = ppm :: any
  api.windows = false
  api.try = function(argv: { string })
    error("cannot run " .. argv[1] .. ": not found")
  end
  return fake
end

ppm.test("a command falls back to herdr-app.exe", function()
  local fake = no_linux_app()
  herdr.run("tab.select", "--id", "t1")
  eq(fake.ran, { "herdr-app.exe do tab.select --id t1" })
end)

ppm.test("the background listing falls back to herdr-app.exe", function()
  local fake = no_linux_app()
  herdr.refresh_workspaces()
  fake.spawned[1].done(false, "", "cannot run herdr-app: not found")
  eq(fake.spawned[2].line, "herdr-app.exe ls")
  herdr.run("tab.select", "--id", "t1")
  eq(fake.ran, { "herdr-app.exe do tab.select --id t1" })
end)
