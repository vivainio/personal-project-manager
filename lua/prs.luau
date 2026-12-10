-- The `prs` view: your open pull requests, in any repository.
-- Type `@name` to narrow to a project.

local lib = ppm.lib
local view: View
type PrItem = PrContext & { id: string, kind: "pr", url: string, info: GhPr }

local prs: { GhPr } = {}
local fetching = false
local problem: string? = nil
local details: { [string]: FetchState } = {} -- by url
local root: string? = nil
local mine = false
local request = 0

local function items(): { PrItem }
  local list: { PrItem } = {}
  for _, pr in prs do
    -- gh pr list leaves out repository, which gh search prs includes.
    local repo = if pr.repository then pr.repository.nameWithOwner else pr.url:match("^https?://[^/]+/([^/]+/[^/]+)/pull/")
    if not repo then
      continue
    end
    local item: PrItem = lib.repo_fields({
      id = pr.url,
      kind = "pr",
      url = pr.url,
      number = pr.number,
      info = pr,
    }, repo)
    if root then
      item.dir, item.cwd, item.cloned = root, root, true
    end
    table.insert(list, item)
  end
  return list
end

local function update()
  local title = if root then "prs · " .. lib.tilde(root) .. (if mine then " · mine" else " · all") else "prs"
  view.title = title .. (if fetching then " (fetching…)" elseif problem then " (failed)" else "")
  view:set(items())
end

local function fetch()
  if fetching then
    return
  end
  fetching, problem, details = true, nil, {}
  update()
  local fields = "number,title,author,createdAt,url,isDraft"
  local argv = if root then { "gh", "pr", "list", "--state", "open", "--limit", "200", "--json", fields }
    else { "gh", "search", "prs", "--author", "@me", "--state", "open", "--sort", "updated", "--limit", "200",
      "--json", fields .. ",repository" }
  if root and mine then
    table.insert(argv, "--author")
    table.insert(argv, "@me")
  end
  request += 1
  local current = request
  ppm.spawn(argv, function(ok, out, err)
    if current ~= request then
      return
    end
    fetching = false
    if ok then
      prs = ppm.json(out)
    else
      local message = lib.oneline(err)
      problem = message
      ppm.message(message)
    end
    update()
  end, { urgent = true, cwd = root })
end

local function show(dir: string?, only_mine: boolean)
  if dir ~= root or only_mine ~= mine then
    root, mine, prs, fetching = dir, only_mine, {}, false
    fetch()
    ppm.show("prs", "")
  else
    if dir then
      fetch()
    end
    ppm.show("prs", if dir then "" else nil)
  end
end

function lib.open_repo_prs(ctx, only_mine)
  if ctx.root then
    show(ctx.root, only_mine)
  end
end

function lib.open_my_prs()
  show(nil, false)
end

local function row(item: PrItem): { Cell }
  local pr = item.info
  return {
    { { text = item.name, match = true }, { text = " #" .. item.number, fg = "cyan" } } :: { Span },
    { { text = if pr.isDraft then "draft " else "", dim = true }, { text = pr.title } } :: { Span },
    { text = lib.age(ppm.parse_time(pr.createdAt)), dim = true },
  }
end

local function load_detail(item: PrItem)
  details[item.id] = { loading = true }
  local fields = "body,headRefName,baseRefName,reviewDecision,additions,deletions,statusCheckRollup"
  local argv = { "gh", "pr", "view", tostring(item.number), "--repo", item.repo, "--json", fields }
  lib.fetch_json(argv, { key = "pr", urgent = true }, function(result)
    details[item.id] = result
    view:refresh(item.id)
  end)
end

local function check_lines(checks: { GhCheck }?): { Cell }
  local lines: { Cell } = {}
  local list: { GhCheck } = checks or {}
  for _, check in list do
    local result = check.conclusion
    if not result or result == "" then
      result = check.state or check.status or "?"
    end
    local color = if result == "SUCCESS" then "green" elseif result == "FAILURE" then "red" else "yellow"
    table.insert(lines, { { text = (result :: string):lower() .. " ", fg = color }, { text = check.name or check.context or "" } } :: { Span })
  end
  if #lines == 0 then
    lines = { { text = "no checks", dim = true } }
  end
  return lines
end

local function detail(item: PrItem): { Section }
  local pr = item.info
  local about: { Cell } = {
    { text = pr.title, bold = true },
    { text = (pr.author and pr.author.login or "ghost") .. "  " .. item.url, dim = true },
  }
  local state = details[item.id]
  -- A fetch for another pull request may have displaced this one in the queue.
  if state == nil or state.loading then
    load_detail(item)
    return { { title = item.repo .. " #" .. item.number, lines = about } }
  elseif state.error then
    table.insert(about, { text = state.error, fg = "red" })
    return { { title = item.repo .. " #" .. item.number, lines = about } }
  end
  local more = state.data
  local review = more.reviewDecision
  table.insert(about, more.headRefName .. " → " .. more.baseRefName .. "  +" .. more.additions .. " -" .. more.deletions)
  if review and review ~= "" then
    table.insert(about, { text = (review:lower():gsub("_", " ")), fg = "yellow" })
  end
  return {
    { title = item.repo .. " #" .. item.number, lines = about },
    { title = "checks", lines = check_lines(more.statusCheckRollup) },
    { title = "description", lines = lib.lines(more.body or "") },
  }
end

view = ppm.view("prs", {
  split = 55,
  columns = { "30%", "fill", 4 } :: { any },
  load = function()
    fetch()
    lib.scan(update)
  end,
  reload = function()
    fetch()
    lib.scan(update)
  end,
  after = function()
    lib.scan(update)
  end,
  row = row,
  filter = function(item: PrItem)
    local pr = item.info
    local project = if item.project then " @" .. item.project else ""
    return item.repo .. project .. " #" .. item.number .. " " .. pr.title
  end,
  detail = detail,
  open = function()
    ppm.command("actions")
    return true
  end,
})
