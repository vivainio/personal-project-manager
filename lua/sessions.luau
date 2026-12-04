-- The `sessions` view: old Claude Code and Codex sessions, to read or resume.
-- ppm reads the transcripts in a subprocess of itself.

local lib = ppm.lib
local herdr = require("@ppm/herdr")
local view: View

local sessions: { Session } = {}
local fetching = false
local problem: string? = nil
local details: { [string]: FetchState } = {} -- by id

local function items(): { SessionItem }
  local list: { SessionItem } = {}
  for _, session in sessions do
    table.insert(list, {
      id = session.id,
      kind = "session",
      tool = session.tool,
      file = session.path,
      dir = session.dir,
      name = lib.basename(session.dir),
      title = session.title,
      info = session,
    })
  end
  return list
end

local function update()
  view.title = if fetching then "sessions (reading…)" elseif problem then "sessions (failed)" else "sessions"
  view:set(items())
end

local function fetch()
  if fetching then
    return
  end
  fetching, problem, details = true, nil, {}
  update()
  lib.fetch_json({ ppm.exe, "--sessions" }, { key = "sessions", urgent = true }, function(result)
    fetching = false
    if result.error then
      problem = result.error
      ppm.message(result.error)
    else
      sessions = result.data
    end
    update()
  end)
end

local function color(tool: string): string
  return if tool == "claude" then "yellow" else "cyan"
end

local function row(item: SessionItem): { Cell }
  return {
    { text = item.name, match = true },
    { { text = item.tool .. " ", fg = color(item.tool) }, { text = item.title, match = true } } :: { Span },
    { text = lib.age(item.info.updated), dim = true },
  }
end

local function load_detail(item: SessionItem)
  details[item.id] = { loading = true }
  local argv = { ppm.exe, "--session", item.tool, item.file }
  lib.fetch_json(argv, { key = "session", urgent = true }, function(result)
    details[item.id] = result
    view:refresh(item.id)
  end)
end

local function detail(item: SessionItem): { Section }
  local info = item.info
  local branch = if info.branch then " · " .. info.branch else ""
  local about: { Cell } = {
    { text = item.title, bold = true },
    { { text = item.tool, fg = color(item.tool) }, { text = " · " .. lib.tilde(item.dir) .. branch, dim = true } } :: { Span },
  }
  if not ppm.is_dir(item.dir) then
    table.insert(about, { text = "the directory is gone", fg = "red" })
  end
  local sections: { Section } = { { title = "session", lines = about } }
  local state = details[item.id]
  -- A fetch for another session may have displaced this one in the queue.
  if state == nil or state.loading then
    load_detail(item)
    return sections
  elseif state.error then
    table.insert(about, { text = state.error, fg = "red" })
    return sections
  end
  local more = state.data :: SessionDetail
  local prompts: { Cell } = {}
  if more.first then
    table.insert(prompts, "› " .. more.first)
    table.insert(prompts, { text = "…", dim = true })
  end
  local recent: { string } = more.prompts or {}
  for _, prompt in recent do
    table.insert(prompts, "› " .. prompt)
  end
  table.insert(sections, { title = "prompts", lines = prompts })
  if more.reply then
    table.insert(sections, { title = "last reply", lines = lib.lines(more.reply) })
  end
  return sections
end

view = ppm.view("sessions", {
  split = 55,
  columns = { "20%", "fill", 4 } :: { any },
  load = fetch,
  reload = fetch,
  row = row,
  -- The directory comes first, so that `^~/path` narrows to it.
  filter = function(item: SessionItem)
    return lib.tilde(item.dir) .. " " .. item.tool .. " " .. item.title
  end,
  detail = detail,
  open = function()
    ppm.command("actions")
    return true
  end,
})

-- The sessions of `dir` and of the directories below it.
function lib.show_sessions(dir)
  -- A space would separate two filter terms.
  ppm.show("sessions", "^" .. (lib.tilde(dir):gsub(" ", "\\ ")))
end

-- Actions ----------------------------------------------------------------------

local function resume_argv(ctx: SessionItem): { string }
  if ctx.tool == "claude" then
    return { "claude", "--resume", ctx.id }
  end
  return { "codex", "resume", ctx.id }
end

-- Both tools look a session up by the directory it was started in.
local function resumable(ctx: SessionItem)
  return ppm.is_dir(ctx.dir)
end

ppm.action({
  on = "session",
  key = "r",
  label = "resume here, in this terminal",
  when = resumable,
  run = function(ctx: SessionItem)
    return ppm.run(resume_argv(ctx))
  end,
})

ppm.action({
  on = "session",
  key = "w",
  label = "resume in a Herdr tab",
  when = resumable,
  run = function(ctx: SessionItem)
    return herdr.open(ctx.dir, ctx.name, resume_argv(ctx))
  end,
})

ppm.action({
  on = "session",
  key = "v",
  label = "view the transcript",
  inline = true,
  run = function(ctx: SessionItem)
    ppm.message("reading the transcript…")
    ppm.spawn({ ppm.exe, "--transcript", ctx.tool, ctx.file }, function(ok, out, err)
      if ok then
        ppm.message("")
        ppm.pager(ctx.title, out)
      else
        ppm.message(lib.oneline(err))
      end
    end, { key = "transcript", urgent = true })
  end,
})

ppm.action({
  on = "session",
  key = "d",
  label = "show the directory in dirs",
  inline = true,
  when = resumable,
  run = function(ctx: SessionItem)
    lib.open_dir(ctx.dir)
  end,
})

ppm.action({
  on = "session",
  key = "y",
  label = "copy session id",
  inline = true,
  run = function(ctx: SessionItem)
    ppm.copy(ctx.id)
  end,
})

ppm.action({
  on = "dir",
  key = "a",
  label = "ai sessions here",
  inline = true,
  run = function(ctx: DirContext)
    lib.show_sessions(ctx.dir)
  end,
})
