-- From WSL, Herdr's app is the Windows `herdr-app.exe`, which Linux won't find
-- under the name `herdr-app`.
local herdr_app: string?

-- Settle on a name, given how starting `herdr-app` went.
local function settle(failure: string?): string
  local missing = failure and failure:find("cannot run herdr-app:", 1, true)
  local name = if missing and not ppm.windows then "herdr-app.exe" else "herdr-app"
  herdr_app = name
  return name
end

-- The name to run. Finding out blocks; `list_in_background` is the other way.
local function herdr_program(): string
  if herdr_app then
    return herdr_app
  end
  local ran, failure = pcall(function()
    ppm.try({ "herdr-app", "--version" })
  end)
  return settle(if ran then nil else tostring(failure))
end

local function herdr_spaces(): { HerdrSpace }
  return ppm.json(ppm.capture({ herdr_program(), "ls" })).spaces
end

local function herdr_machine(spaces: { HerdrSpace }?): string?
  local configured = ppm.getenv("PPM_HERDR_MACHINE")
  if configured and configured ~= "" then
    return configured
  end
  local terminal = ppm.getenv("HC_TERMINAL_ID")
  if not terminal then
    return nil
  end
  local machine: string? = nil
  for _, space in ipairs(spaces or herdr_spaces()) do
    if space.machine and space.machine ~= "" then
      local address = space.machine .. "/" .. terminal
      for _, tab in ipairs(space.tabs) do
        for _, pane in ipairs(tab.terminals) do
          if pane.terminal == address or table.find(pane.sub_agents or {}, address) then
            if machine and machine ~= space.machine then
              return nil
            end
            machine = space.machine
          end
        end
      end
    end
  end
  return machine
end

local function command(action: string, spaces: { HerdrSpace }?, ...: string): { string }?
  local program = herdr_program()
  local argv = { program, "do", action, ... }
  -- Scripted space creation defaults to the app host. Route Linux paths to WSL.
  if action == "space.new" and program == "herdr-app.exe" and ppm.getenv("WSL_DISTRO_NAME") then
    local machine = herdr_machine(spaces)
    if not machine then
      ppm.message("Cannot detect the Herdr machine. Set PPM_HERDR_MACHINE to its name in Herdr App.")
      return nil
    end
    table.insert(argv, "--machine")
    table.insert(argv, machine)
  end
  return argv
end

local function run(action: string, ...: string): boolean
  local argv = command(action, nil, ...)
  return if argv then ppm.run(argv) else false
end

-- Arguments that start `program` in `dir`, in a new space or tab.
local function program_args(program: string, name: string, dir: string): { string }
  return { "--name", name, "--folder", dir, "--argv", ppm.to_json({ program }) }
end

-- `action` is "space.new" or "tab.new".
local function launch_agent(ctx: Place, action: string, agent: string): boolean
  return run(action, table.unpack(program_args(agent, ctx.name, ctx.dir)))
end

local function claude(ctx: Place, action: string): boolean
  return launch_agent(ctx, action, "claude")
end

-- A workspace switch can match its name even when its saved folder differs.
local function find_space(spaces: { HerdrSpace }, machine: string?, dir: string, name: string?): HerdrSpace?
  local best: HerdrSpace? = nil
  local best_score: number? = nil
  for _, space in ipairs(spaces) do
    if not machine or space.machine == machine then
      local score = if space.folder == dir then 1 else 0
      if name and space.name == name then
        score += 2
      end
      if score > 0 and (not best_score or score > (best_score :: number) or (score == best_score and space.active == true)) then
        best, best_score = space, score
      end
    end
  end
  return best
end

local function workspace_for(dir: string, name: string?): HerdrSpace?
  local spaces = herdr_spaces()
  return find_space(spaces, herdr_machine(spaces), dir, name)
end

local function space_for(dir: string, name: string?): string?
  local space = workspace_for(dir, name)
  return space and space.id
end

-- In a new tab of the directory's space, or else in a new space.
local function agent_in_background(ctx: DirContext, task: string, agent: string): boolean
  local id = space_for(ctx.dir)
  local args = program_args(agent, ctx.name, ctx.dir)
  if id then
    table.insert(args, 1, id)
    table.insert(args, 1, "--space")
  end
  if task ~= "" then
    table.insert(args, "--task")
    table.insert(args, task)
  end
  table.insert(args, "--focus")
  table.insert(args, "false")
  return run(if id then "tab.new" else "space.new", table.unpack(args))
end

-- Start `argv` in a new tab of the directory's space, or else in a new space.
local function open(dir: string, name: string, argv: { string }): boolean
  local ok, id = pcall(space_for, dir)
  local args = { "--name", name, "--folder", dir, "--argv", ppm.to_json(argv) }
  if ok and id then
    return run("tab.new", "--space", id, table.unpack(args))
  end
  return run("space.new", table.unpack(args))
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
  return run("tab.new", "--space", space.id, table.unpack(program_args("lazygit", "lazygit", ctx.dir)))
end

-- List the spaces without blocking: until a name is settled on, the listing
-- itself is what finds out.
local function list_in_background(done: Done, urgent: boolean)
  local program = herdr_app or "herdr-app"
  ppm.spawn({ program, "ls" }, function(ok, out, err)
    local name = herdr_app or settle(if ok then nil else err)
    if name ~= program then
      ppm.spawn({ name, "ls" }, done, { urgent = urgent })
      return
    end
    done(ok, out, err)
  end, { urgent = urgent })
end

local cached_spaces: { HerdrSpace } = {}
local cached_machine: string? = nil
local changed: { () -> () } = {}
-- Callbacks of the refresh under way, if any.
local waiting: { (string?) -> () }? = nil

-- Call `listener` whenever the cached spaces have been read again.
local function on_workspaces_changed(listener: () -> ())
  table.insert(changed, listener)
end

local function cached_space_for(dir: string, name: string): string?
  local space = find_space(cached_spaces, cached_machine, dir, name)
  return space and space.id
end

-- Read the spaces in the background, then call `done` with any problem.
local function refresh_workspaces(done: ((string?) -> ())?)
  if waiting then
    if done then
      table.insert(waiting, done)
    end
    return
  end
  local callbacks: { (string?) -> () } = if done then { done } else {}
  waiting = callbacks
  list_in_background(function(ok, out, err)
    waiting = nil
    local problem: string? = nil
    if not ok then
      problem = "Herdr workspace lookup failed: " .. (if err ~= "" then err else out)
    else
      local parsed, listing = pcall(ppm.json, out)
      if not parsed or type(listing) ~= "table" or type(listing.spaces) ~= "table" then
        problem = "Herdr returned an invalid workspace listing"
      else
        cached_spaces = listing.spaces
        cached_machine = herdr_machine(cached_spaces)
        for _, listener in changed do
          listener()
        end
      end
    end
    for _, callback in callbacks do
      callback(problem)
    end
  end, done ~= nil)
end

local switching = false

local function end_switch(problem: string?)
  switching = false
  if problem then
    ppm.flash(problem)
  end
end

-- Select space `id`, or make one when there is none. A cached id may be stale,
-- so with `from_cache` a failure reads the spaces again and has one more go.
local function select_space(ctx: DirContext, id: string?, from_cache: boolean)
  local argv = if id
    then command("space.select", cached_spaces, "--id", id)
    else command("space.new", cached_spaces, table.unpack(program_args("claude", ctx.name, ctx.dir)))
  if not argv then
    return end_switch()
  end
  ppm.spawn(argv, function(ok, out, err)
    if not ok and from_cache then
      refresh_workspaces(function(problem)
        if problem then
          end_switch(problem)
        else
          select_space(ctx, cached_space_for(ctx.dir, ctx.name), false)
        end
      end)
    elseif not ok then
      end_switch("Herdr workspace switch failed: " .. (if err ~= "" then err else out))
    else
      end_switch()
      if not id then
        refresh_workspaces()
      end
    end
  end, { urgent = true })
end

local function switch_workspace(ctx: DirContext)
  if switching then
    ppm.flash("Herdr workspace switch already running")
    return
  end
  switching = true
  local id = cached_space_for(ctx.dir, ctx.name)
  if id then
    select_space(ctx, id, true)
    return
  end
  refresh_workspaces(function(problem)
    if problem then
      end_switch(problem)
    else
      select_space(ctx, cached_space_for(ctx.dir, ctx.name), false)
    end
  end)
end

return {
  run = run,
  claude = claude,
  launch_agent = launch_agent,
  agent_in_background = agent_in_background,
  claude_in_background = function(ctx: DirContext, task: string): boolean
    return agent_in_background(ctx, task, "claude")
  end,
  space_for = space_for,
  switch_workspace = switch_workspace,
  refresh_workspaces = refresh_workspaces,
  on_workspaces_changed = on_workspaces_changed,
  cached_space_for = cached_space_for,
  open_lazygit = open_lazygit,
  open = open,
}
