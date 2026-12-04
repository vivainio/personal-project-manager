-- The built-in action menus. ~/.config/ppm/init.luau runs after all built-ins
-- and can add to, replace or remove anything.

local herdr = require("@ppm/herdr")

local function claude_space(ctx)
  return herdr.run("space.new", "--name", ctx.name, "--folder", ctx.dir, "--argv", '["claude"]')
end

local function clone(ctx)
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

ppm.action({
  on = "dir",
  key = "c",
  label = "claude",
  actions = {
    { key = "c", label = "in a new space", run = claude_space },
    {
      key = "t",
      label = "in a new tab of the current space",
      run = function(ctx)
        return herdr.run("tab.new", "--name", ctx.name, "--folder", ctx.dir, "--argv", '["claude"]')
      end,
    },
    {
      key = "b",
      label = "in the background, with an optional task",
      run = function(ctx)
        local task = ppm.prompt("task (enter for none): ")
        if not task then
          return
        end
        local id = herdr.space_for(ctx.dir)
        local args = id and { "tab.new", "--space", id } or { "space.new" }
        for _, arg in ipairs({ "--name", ctx.name, "--folder", ctx.dir, "--argv", '["claude"]' }) do
          table.insert(args, arg)
        end
        if task ~= "" then
          table.insert(args, "--task")
          table.insert(args, task)
        end
        table.insert(args, "--focus")
        table.insert(args, "false")
        return herdr.run(table.unpack(args))
      end,
    },
    { key = "h", label = "here, in this terminal", run = "claude" },
  },
})

ppm.action({
  on = "dir",
  key = "p",
  label = "git pull",
  inline = true,
  run = function(ctx)
    ppm.lib.pull(ctx)
  end,
  when = function(ctx)
    return ctx.root ~= nil
  end,
})

ppm.action({
  on = "dir",
  key = "f",
  label = "open file manager",
  run = function(ctx: { dir: string })
    local manager = ppm.getenv("PPM_FILE_MANAGER")
    return ppm.run({ if manager and manager ~= "" then manager else "yazi", ctx.dir })
  end,
})

ppm.action({
  on = "dir",
  key = "s",
  label = "find a file…",
  inline = true,
  run = function(ctx)
    ppm.lib.find_file(ctx)
  end,
})

-- Files, changed or found ------------------------------------------------------

-- The leading `./` keeps a name starting with a dash from being read as an option.
local edit = '${VISUAL:-${EDITOR:-vi}} "./$PPM_FILE"'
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
  run = function(ctx)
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
  run = function(ctx)
    ppm.copy(ctx.cwd .. "/" .. ctx.file)
  end,
})

-- Branches -------------------------------------------------------------------

local function switch(ctx)
  return ppm.run({ "git", "switch", "--no-guess", ctx.branch })
end

ppm.action({ on = "branch", key = "s", label = "switch to branch", run = switch })

ppm.action({
  on = "branch",
  key = "c",
  label = "switch, then claude in a new space",
  run = function(ctx)
    return switch(ctx) and claude_space(ctx)
  end,
})

ppm.action({
  on = "branch",
  key = "l",
  label = "log with patches",
  run = function(ctx)
    return ppm.run({ "git", "log", "-p", ctx.branch, "--" })
  end,
})

-- GitHub repositories ----------------------------------------------------------

ppm.action({
  on = "repo",
  key = "f",
  label = "find a file…",
  inline = true,
  when = function(ctx)
    return ctx.cloned == true
  end,
  run = function(ctx)
    ppm.lib.find_file(ctx)
  end,
})

ppm.action({
  on = "repo",
  key = "d",
  label = "show the clone in dirs",
  inline = true,
  when = function(ctx)
    return ctx.cloned == true
  end,
  run = function(ctx)
    ppm.lib.open_dir(ctx.dir)
  end,
})

local function missing(ctx)
  return not ctx.cloned
end

ppm.action({ on = "repo", key = "c", label = "clone", when = missing, run = clone })

ppm.action({
  on = "repo",
  key = "s",
  label = "clone, then claude in a new space",
  when = missing,
  run = function(ctx)
    return clone(ctx) and claude_space(ctx)
  end,
})

ppm.action({
  on = "repo",
  key = "w",
  label = "open in browser",
  run = function(ctx)
    return ppm.run({ "gh", "repo", "view", ctx.repo, "--web" })
  end,
})

ppm.action({
  on = "repo",
  key = "p",
  label = "open pull requests in browser",
  run = function(ctx)
    return ppm.run({ "gh", "pr", "list", "--repo", ctx.repo, "--web" })
  end,
})


-- Pull requests ----------------------------------------------------------------

local function pr(...)
  local argv = { "gh", "pr", ... }
  return function(ctx)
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
  run = function(ctx)
    if not ctx.cloned and not clone(ctx) then
      return false
    end
    -- Run in the clone, which may have just been made.
    ctx.cwd = ctx.dir
    if not ppm.run({ "gh", "pr", "checkout", tostring(ctx.number) }) then
      return false
    end
    ppm.cd(ctx.dir)
  end,
})

-- Branches and changed files, used by key bindings -----------------------------

local lib = ppm.lib

function lib.show_log(ctx)
  if not ctx or not ctx.branch then
    return
  end
  local text = ppm.capture(lib.git(ctx.root, "log", "-n", "200", "--date=short",
    "--format=%h %ad %an: %s%d", "refs/heads/" .. ctx.branch, "--"))
  ppm.pager("log " .. ctx.branch, text)
end

function lib.show_diff(ctx)
  if not ctx or not ctx.file then
    return
  end
  local function with(...)
    local argv = lib.git(ctx.root, ...)
    table.insert(argv, "--")
    table.insert(argv, ctx.file)
    if ctx.orig then
      table.insert(argv, ctx.orig)
    end
    return argv
  end
  local text
  if ctx.status == "??" then
    if ctx.file:sub(-1) == "/" then
      text = ppm.capture(with("ls-files", "--others", "--exclude-standard"))
    else
      -- `--no-index` exits 1 when the files differ, which is the normal case.
      local _, out = ppm.try(lib.git(ctx.root, "diff", "--no-ext-diff", "--no-index", "--", "/dev/null", ctx.file))
      text = out
    end
  else
    local ok, out = ppm.try(with("diff", "--no-ext-diff", "HEAD"))
    -- A repository without commits has no HEAD to compare with.
    text = ok and out or ppm.capture(with("diff", "--no-ext-diff", "--cached"))
  end
  ppm.pager("diff " .. ctx.file, text, { diff = true })
end

function lib.switch_here(ctx)
  if not ctx or not ctx.branch then
    return
  end
  local ok, _, err = ppm.try({ "git", "-C", ctx.root, "switch", "--no-guess", ctx.branch })
  ppm.message(if ok then "switched to " .. ctx.branch else lib.oneline(err))
  ppm.command("reload")
end

-- Copy the first of these fields the selection has.
function lib.copy(...)
  local fields = { ... }
  return function(ctx)
    for _, field in fields do
      if ctx and ctx[field] then
        ppm.copy(tostring(ctx[field]))
        return
      end
    end
  end
end
