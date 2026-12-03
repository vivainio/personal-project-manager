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
local function find_space(spaces, machine, dir, name)
  local best, best_score
  for _, space in ipairs(spaces) do
    if not machine or space.machine == machine then
      local score = if space.folder == dir then 1 else 0
      if name and space.name == name then
        score += 2
      end
      if score > 0 and (not best_score or score > best_score or (score == best_score and space.active)) then
        best, best_score = space, score
      end
    end
  end
  return best
end

local function workspace_for(dir: string, name: string?)
  local spaces = herdr_spaces()
  return find_space(spaces, herdr_machine(spaces), dir, name)
end

local function space_for(dir: string, name: string?): string?
  local space = workspace_for(dir, name)
  return space and space.id
end

local function open_lazygit(ctx: { dir: string }): boolean
  local ok, space = pcall(workspace_for, ctx.dir)
  if not ok or not space then
    return ppm.run({ "lazygit" })
  end
  for _, tab in ipairs(space.tabs) do
    if tab.name and tab.name:lower() == "lazygit" then
      return run("tab.select", "--id", tab.id)
    end
    for _, pane in ipairs(tab.terminals) do
      if pane.app == "lazygit" then
        return run("tab.select", "--id", tab.id)
      end
    end
  end
  return run("tab.new", "--space", space.id, "--name", "lazygit", "--folder", ctx.dir, "--argv", '["lazygit"]')
end

local function list_in_background(done, urgent)
  local program = herdr_app or "herdr-app"
  ppm.spawn({ program, "ls" }, function(ok, out, err)
    if not ok and not herdr_app and not ppm.windows and err:find("cannot run herdr-app:", 1, true) == 1 then
      herdr_app = "herdr-app.exe"
      ppm.spawn({ herdr_app, "ls" }, done, { urgent = urgent })
      return
    end
    herdr_app = program
    done(ok, out, err)
  end, { urgent = urgent })
end

local cached_spaces = {}
local cached_machine
local listeners: { (string?) -> () }? = nil

local function cached_space_for(dir: string, name: string): string?
  local space = find_space(cached_spaces, cached_machine, dir, name)
  return space and space.id
end

local function refresh_workspaces(done: ((string?) -> ())?)
  if listeners then
    if done then
      table.insert(listeners, done)
    end
    return
  end
  local callbacks = if done then { done } else {}
  listeners = callbacks
  list_in_background(function(ok, out, err)
    listeners = nil
    local problem
    if not ok then
      problem = "Herdr workspace lookup failed: " .. (if err ~= "" then err else out)
    else
      local parsed, listing = pcall(ppm.json, out)
      if not parsed or type(listing) ~= "table" or type(listing.spaces) ~= "table" then
        problem = "Herdr returned an invalid workspace listing"
      else
        cached_spaces = listing.spaces
        cached_machine = herdr_machine(cached_spaces)
        local dirs = ppm.views.dirs
        if dirs then
          dirs:refresh()
        end
      end
    end
    for _, callback in callbacks do
      callback(problem)
    end
  end, done ~= nil)
end

local switching = false
local function switch_workspace(ctx: { dir: string, name: string })
  if switching then
    ppm.flash("Herdr workspace switch already running")
    return
  end
  switching = true

  local select_space
  local function lookup(problem: string?)
    if problem then
      switching = false
      ppm.flash(problem)
      return
    end
    select_space(cached_space_for(ctx.dir, ctx.name), false)
  end

  function select_space(id: string?, from_cache: boolean)
    local argv = if id then command("space.select", cached_spaces, "--id", id)
      else command("space.new", cached_spaces, "--name", ctx.name, "--folder", ctx.dir, "--argv", '["claude"]')
    if not argv then
      switching = false
      return
    end
    ppm.spawn(argv, function(selected, response, stderr)
      if not selected and from_cache then
        refresh_workspaces(lookup)
        return
      end
      switching = false
      if not selected then
        ppm.flash("Herdr workspace switch failed: " .. (if stderr ~= "" then stderr else response))
      elseif not id then
        refresh_workspaces()
      end
    end, { urgent = true })
  end

  local id = cached_space_for(ctx.dir, ctx.name)
  if id then
    select_space(id, true)
  else
    refresh_workspaces(lookup)
  end
end

return {
  run = run,
  space_for = space_for,
  switch_workspace = switch_workspace,
  refresh_workspaces = refresh_workspaces,
  cached_space_for = cached_space_for,
  open_lazygit = open_lazygit,
}
