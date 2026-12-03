-- From WSL, Herdr's app is the Windows `herdr-app.exe`, which Linux won't find
-- under the name `herdr-app`.
local herdr_app
local function herdr_program()
  if not herdr_app then
    herdr_app = "herdr-app"
    if not ppm.windows and not pcall(ppm.try, { "herdr-app", "--version" }) then
      herdr_app = "herdr-app.exe"
    end
  end
  return herdr_app
end

local function herdr_spaces()
  return ppm.json(ppm.capture({ herdr_program(), "ls" })).spaces
end

local function herdr_machine(spaces)
  local configured = ppm.getenv("PPM_HERDR_MACHINE")
  if configured and configured ~= "" then
    return configured
  end
  local terminal = ppm.getenv("HC_TERMINAL_ID")
  if not terminal then
    return
  end
  local machine
  for _, space in ipairs(spaces or herdr_spaces()) do
    if space.machine and space.machine ~= "" then
      local address = space.machine .. "/" .. terminal
      for _, tab in ipairs(space.tabs) do
        for _, pane in ipairs(tab.terminals) do
          if pane.terminal == address or table.find(pane.sub_agents or {}, address) then
            if machine and machine ~= space.machine then
              return
            end
            machine = space.machine
          end
        end
      end
    end
  end
  return machine
end

local function command(action, spaces, ...)
  local program = herdr_program()
  local argv = { program, "do", action, ... }
  -- Scripted space creation defaults to the app host. Route Linux paths to WSL.
  if action == "space.new" and program == "herdr-app.exe" and ppm.getenv("WSL_DISTRO_NAME") then
    local machine = herdr_machine(spaces)
    if not machine then
      ppm.message("Cannot detect the Herdr machine. Set PPM_HERDR_MACHINE to its name in Herdr App.")
      return
    end
    table.insert(argv, "--machine")
    table.insert(argv, machine)
  end
  return argv
end

local function run(action, ...)
  local argv = command(action, nil, ...)
  return argv and ppm.run(argv) or false
end

-- A workspace switch can match its name even when its saved folder differs.
local function find_space(spaces, dir, name)
  local machine = herdr_machine(spaces)
  local best, best_score
  for _, space in ipairs(spaces) do
    if not machine or space.machine == machine then
      local score = if space.folder == dir then 1 else 0
      if name and space.name == name then
        score += 2
      end
      if score > 0 and (not best_score or score > best_score or (score == best_score and space.active)) then
        best, best_score = space.id, score
      end
    end
  end
  return best
end

local function space_for(dir, name)
  return find_space(herdr_spaces(), dir, name)
end

local function list_in_background(done)
  local program = herdr_app or "herdr-app"
  ppm.spawn({ program, "ls" }, function(ok, out, err)
    if not ok and not herdr_app and not ppm.windows and err:find("cannot run herdr-app:", 1, true) == 1 then
      herdr_app = "herdr-app.exe"
      ppm.spawn({ herdr_app, "ls" }, done, { urgent = true })
      return
    end
    herdr_app = program
    done(ok, out, err)
  end, { urgent = true })
end

local switching = false
local function switch_workspace(ctx: { dir: string, name: string })
  if switching then
    ppm.flash("Herdr workspace switch already running")
    return
  end
  switching = true
  list_in_background(function(ok, out, err)
    if not ok then
      switching = false
      ppm.flash("Herdr workspace lookup failed: " .. (if err ~= "" then err else out))
      return
    end
    local parsed, listing = pcall(ppm.json, out)
    if not parsed or type(listing) ~= "table" or type(listing.spaces) ~= "table" then
      switching = false
      ppm.flash("Herdr returned an invalid workspace listing")
      return
    end

    local spaces = listing.spaces
    local id = find_space(spaces, ctx.dir, ctx.name)
    local argv = if id then command("space.select", spaces, "--id", id)
      else command("space.new", spaces, "--name", ctx.name, "--folder", ctx.dir, "--argv", '["claude"]')
    if not argv then
      switching = false
      return
    end
    ppm.spawn(argv, function(selected, response, stderr)
      switching = false
      if not selected then
        ppm.flash("Herdr workspace switch failed: " .. (if stderr ~= "" then stderr else response))
      end
    end, { urgent = true })
  end)
end

return { run = run, space_for = space_for, switch_workspace = switch_workspace }
