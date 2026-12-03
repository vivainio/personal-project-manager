local lib = ppm.lib

type PullJob = {
  id: string,
  title: string,
  dir: string,
  state: "running" | "finished" | "failed",
  output: string?,
}

local history: { PullJob } = {}
local pulling: { [string]: boolean } = {}

local view = ppm.view("jobs", {
  load = function(self)
    self:set(history)
  end,
  row = function(job: PullJob)
    return { {
      { text = job.title, match = true },
      { text = "  " .. job.state, fg = if job.state == "failed" then "red" else nil, dim = true },
    } }
  end,
  filter = function(job: PullJob)
    return job.title
  end,
  detail = function(job: PullJob)
    return { { title = job.state, lines = lib.lines(job.output or job.dir) } }
  end,
  open = function(job: PullJob)
    if job.output then
      ppm.pager(job.title .. " (" .. job.state .. ")", job.output)
    end
    return true
  end,
})

function lib.pull(ctx: { root: string })
  local root = ctx.root
  local title = "git pull · " .. lib.basename(root)
  if pulling[root] then
    ppm.flash(title .. " is already running")
    return
  end
  local job: PullJob = { id = tostring(#history + 1), title = title, dir = root, state = "running" }
  pulling[root] = true
  table.insert(history, 1, job)
  view:set(history)
  ppm.flash(title .. " started · F4 Jobs")

  local argv = lib.git(root, "-c", "credential.interactive=false", "-c", "core.editor=false", "pull", "--no-edit")
  ppm.spawn(argv, function(ok, out, err)
    pulling[root] = nil
    job.state = if ok then "finished" else "failed"
    local output = out .. (if out ~= "" and err ~= "" and not out:match("\n$") then "\n" else "") .. err
    job.output = if output ~= "" then output else "No output"
    view:refresh(job.id)
    ppm.flash(title .. " " .. job.state .. " · F4 Jobs")
    local dirs = ppm.views.dirs
    if dirs and dirs.reload then
      dirs.reload(dirs, { dir = root })
    end
  end, { cwd = root, urgent = true })
end
