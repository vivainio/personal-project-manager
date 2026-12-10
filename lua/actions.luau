-- The built-in action menus. ~/.config/ppm/init.luau runs after all built-ins
-- and can add to, replace or remove anything.

local herdr = require("@ppm/herdr")

local function claude_space(ctx: Place)
  return herdr.claude(ctx, "space.new")
end

local function clone(ctx: RepoContext)
  -- git creates the missing parent directories.
  return ppm.run({ "gh", "repo", "clone", ctx.repo, ctx.dir })
end

-- Directories ----------------------------------------------------------------

ppm.action({
  on = "dir",
  key = "w",
  label = "workspace: switch to its space, or new one with claude",
  inline = true,
  run = herdr.switch_workspace,
})

ppm.action({
  on = "dir",
  key = "g",
  label = "open LazyGit",
  run = herdr.open_lazygit,
})

local function agent_entries(key: string, agent: string): { ActionSpec }
  return {
    {
      key = key,
      label = "in a new space",
      run = function(ctx: DirContext): boolean
        return herdr.launch_agent(ctx, "space.new", agent)
      end,
    },
    {
      key = "t",
      label = "in a new tab of the current space",
      run = function(ctx: DirContext): boolean
        return herdr.launch_agent(ctx, "tab.new", agent)
      end,
    },
    {
      key = "b",
      label = "in the background, with an optional task",
      run = function(ctx: DirContext): boolean?
        local task = ppm.prompt("task (enter for none): ")
        return if task then herdr.agent_in_background(ctx, task, agent) else nil
      end,
    },
    { key = "h", label = "here, in this terminal", run = agent },
  }
end

ppm.action({ on = "dir", key = "c", label = "claude", actions = agent_entries("c", "claude") })
ppm.action({ on = "dir", key = "x", label = "codex", actions = agent_entries("x", "codex") })

ppm.action({
  on = "dir",
  key = "p",
  label = "git pull",
  inline = true,
  run = function(ctx: DirContext)
    ppm.lib.pull({ root = ctx.root :: string }) -- `when` ensures a root
  end,
  when = function(ctx: DirContext)
    return ctx.root ~= nil
  end,
})

ppm.action({
  on = "dir",
  key = "o",
  label = "open current branch's pull request in browser",
  when = function(ctx: DirContext)
    return ctx.root ~= nil
  end,
  run = function()
    return ppm.run({ "gh", "pr", "view", "--web" })
  end,
})

ppm.action({
  on = "dir",
  key = "r",
  label = "show open pull requests",
  when = function(ctx: DirContext)
    return ctx.root ~= nil
  end,
  actions = {
    {
      key = "a",
      label = "all",
      inline = true,
      run = function(ctx: DirContext)
        ppm.lib.open_repo_prs(ctx, false)
      end,
    },
    {
      key = "m",
      label = "mine",
      inline = true,
      run = function(ctx: DirContext)
        ppm.lib.open_repo_prs(ctx, true)
      end,
    },
  },
})

ppm.action({
  on = "dir",
  key = "f",
  label = "open file manager",
  run = function(ctx: DirContext)
    local manager = ppm.getenv("PPM_FILE_MANAGER")
    return ppm.run({ if manager and manager ~= "" then manager else "yazi", ctx.dir })
  end,
})

ppm.action({
  on = "dir",
  key = "s",
  label = "find a file…",
  inline = true,
  run = function(ctx: DirContext)
    ppm.lib.find_file(ctx)
  end,
})

-- Files, changed or found ------------------------------------------------------

-- The leading `./` keeps a name starting with a dash from being read as an option.
local edit: string | () -> boolean = '${VISUAL:-${EDITOR:-vi}} "./$PPM_FILE"'
local open = 'if command -v open >/dev/null; then open "./$PPM_FILE"; else xdg-open "./$PPM_FILE"; fi'
if ppm.windows then
  edit = function()
    local editor = ppm.getenv("VISUAL") or ppm.getenv("EDITOR") or "notepad"
    return ppm.sh(editor .. ' ".\\%PPM_FILE%"')
  end
  open = 'start "" ".\\%PPM_FILE%"'
end

ppm.action({
  on = "file",
  key = "v",
  label = "view with bat",
  run = function(ctx: FileContext)
    -- Always page, or a short file would be gone as soon as it was shown.
    return ppm.run({ "bat", "--paging=always", "--", ctx.file })
  end,
})
ppm.action({ on = "file", key = "e", label = "edit", run = edit })
ppm.action({ on = "file", key = "o", label = "open with the default application", run = open })

ppm.action({
  on = "file",
  key = "y",
  label = "copy path",
  inline = true,
  run = function(ctx: FileContext)
    ppm.copy(ctx.cwd .. "/" .. ctx.file)
  end,
})

-- Branches -------------------------------------------------------------------

local function switch(ctx: BranchContext & DirContext)
  return ppm.run({ "git", "switch", "--no-guess", ctx.branch })
end

ppm.action({ on = "branch", key = "s", label = "switch to branch", run = switch })

ppm.action({
  on = "branch",
  key = "c",
  label = "switch, then claude in a new space",
  run = function(ctx: BranchContext & DirContext)
    return switch(ctx) and claude_space(ctx)
  end,
})

ppm.action({
  on = "branch",
  key = "l",
  label = "log with patches",
  run = function(ctx: BranchContext)
    return ppm.run({ "git", "log", "-p", ctx.branch, "--" })
  end,
})

-- GitHub repositories ----------------------------------------------------------

local function cloned(ctx: RepoContext)
  return ctx.cloned
end

local function missing(ctx: RepoContext)
  return not ctx.cloned
end

ppm.action({
  on = "repo",
  key = "f",
  label = "find a file…",
  inline = true,
  when = cloned,
  run = function(ctx: RepoContext)
    ppm.lib.find_file(ctx)
  end,
})

ppm.action({
  on = "repo",
  key = "d",
  label = "show the clone in dirs",
  inline = true,
  when = cloned,
  run = function(ctx: RepoContext)
    ppm.lib.open_dir(ctx.dir)
  end,
})

ppm.action({ on = "repo", key = "c", label = "clone", when = missing, run = clone })

ppm.action({
  on = "repo",
  key = "s",
  label = "clone, then claude in a new space",
  when = missing,
  run = function(ctx: RepoContext)
    return clone(ctx) and claude_space(ctx)
  end,
})

ppm.action({
  on = "repo",
  key = "w",
  label = "open in browser",
  run = function(ctx: RepoContext)
    return ppm.run({ "gh", "repo", "view", ctx.repo, "--web" })
  end,
})

ppm.action({
  on = "repo",
  key = "p",
  label = "open pull requests in browser",
  run = function(ctx: RepoContext)
    return ppm.run({ "gh", "pr", "list", "--repo", ctx.repo, "--web" })
  end,
})


-- Pull requests ----------------------------------------------------------------

local function pr(...)
  local argv = { "gh", "pr", ... }
  return function(ctx: PrContext)
    local full = table.clone(argv)
    table.insert(full, 4, tostring(ctx.number))
    table.insert(full, "--repo")
    table.insert(full, ctx.repo)
    return ppm.run(full)
  end
end

ppm.action({ on = "pr", key = "w", label = "open in browser", run = pr("view", "--web") })
ppm.action({ on = "pr", key = "d", label = "diff", pause = true, run = pr("diff") })
ppm.action({ on = "pr", key = "v", label = "read in the terminal", pause = true, run = pr("view", "--comments") })
ppm.action({
  on = "pr",
  key = "c",
  label = "check out (cloning first if needed)",
  quit = true,
  run = function(ctx: PrContext): boolean?
    if not ctx.cloned and not clone(ctx) then
      return false
    end
    -- Run in the clone, which may have just been made.
    ctx.cwd = ctx.dir
    if not ppm.run({ "gh", "pr", "checkout", tostring(ctx.number) }) then
      return false
    end
    ppm.cd(ctx.dir)
    return nil
  end,
})
