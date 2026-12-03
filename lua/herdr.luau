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

local function run(action, ...)
  local program = herdr_program()
  local argv = { program, "do", action, ... }
  -- Scripted space creation defaults to the app host. Route Linux paths to WSL.
  if action == "space.new" and program == "herdr-app.exe" and ppm.getenv("WSL_DISTRO_NAME") then
    local machine = herdr_machine()
    if not machine then
      ppm.message("Cannot detect the Herdr machine. Set PPM_HERDR_MACHINE to its name in Herdr App.")
      return false
    end
    table.insert(argv, "--machine")
    table.insert(argv, machine)
  end
  return ppm.run(argv)
end

-- A workspace switch can match its name even when its saved folder differs.
local function space_for(dir, name)
  local spaces = herdr_spaces()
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

return { run = run, space_for = space_for }
