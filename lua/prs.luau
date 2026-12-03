-- The `prs` view: open pull requests in your repositories and your orgs'.
-- Type `@name` to narrow to a project.

local lib = ppm.lib
local view

local prs = {}
local fetching = false
local problem = nil
local details = {} -- details[url] = "loading" | table | { error }

local function items()
  local list = {}
  for _, pr in prs do
    table.insert(list, lib.repo_fields({
      id = pr.url,
      kind = "pr",
      url = pr.url,
      number = pr.number,
      info = pr,
    }, pr.repository.nameWithOwner))
  end
  return list
end

local function update()
  view.title = if fetching then "prs (fetching…)" elseif problem then "prs (failed)" else "prs"
  view:set(items())
end

local function search(login)
  local argv = { "gh", "search", "prs", "--state", "open", "--sort", "updated", "--limit", "200" }
  local owners = { login }
  for _, org in ppm.settings.orgs do
    table.insert(owners, org)
  end
  for _, owner in owners do
    table.insert(argv, "--owner")
    table.insert(argv, owner)
  end
  table.insert(argv, "--json")
  table.insert(argv, "number,title,repository,author,createdAt,url,isDraft")
  ppm.spawn(argv, function(ok, out, err)
    fetching = false
    if ok then
      prs = ppm.json(out)
    else
      problem = lib.oneline(err)
      ppm.message(problem)
    end
    update()
  end, { urgent = true })
end

local function fetch()
  if fetching then
    return
  end
  fetching, problem, details = true, nil, {}
  update()
  ppm.spawn({ "gh", "api", "user", "--jq", ".login" }, function(ok, out, err)
    if ok then
      search((out:gsub("%s+$", "")))
    else
      fetching, problem = false, lib.oneline(err)
      ppm.message(problem)
      update()
    end
  end, { urgent = true })
end

local function row(item)
  local pr = item.info
  return {
    { { text = item.name, match = true }, { text = " #" .. item.number, fg = "cyan" } },
    { { text = if pr.isDraft then "draft " else "", dim = true }, { text = pr.title } },
    { text = lib.age(ppm.parse_time(pr.createdAt)), dim = true },
  }
end

local function load_detail(item)
  details[item.id] = "loading"
  local fields = "body,headRefName,baseRefName,reviewDecision,additions,deletions,statusCheckRollup"
  local argv = { "gh", "pr", "view", tostring(item.number), "--repo", item.repo, "--json", fields }
  ppm.spawn(argv, function(ok, out, err)
    details[item.id] = if ok then ppm.json(out) else { error = lib.oneline(err) }
    view:refresh(item.id)
  end, { key = "pr", urgent = true })
end

local function check_lines(checks)
  local lines = {}
  for _, check in checks or {} do
    local result = check.conclusion
    if not result or result == "" then
      result = check.state or check.status or "?"
    end
    local color = if result == "SUCCESS" then "green" elseif result == "FAILURE" then "red" else "yellow"
    table.insert(lines, { { text = result:lower() .. " ", fg = color }, { text = check.name or check.context or "" } })
  end
  if #lines == 0 then
    lines = { { text = "no checks", dim = true } }
  end
  return lines
end

local function detail(item)
  local pr = item.info
  local about = {
    { text = pr.title, bold = true },
    { text = (pr.author and pr.author.login or "ghost") .. "  " .. item.url, dim = true },
  }
  local more = details[item.id]
  -- A fetch for another pull request may have displaced this one in the queue.
  if more == nil or more == "loading" then
    load_detail(item)
    return { { title = item.repo .. " #" .. item.number, lines = about } }
  elseif more.error then
    table.insert(about, { text = more.error, fg = "red" })
    return { { title = item.repo .. " #" .. item.number, lines = about } }
  end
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
  columns = { "30%", "fill", 4 },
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
  filter = function(item)
    local pr = item.info
    local project = if item.project then " @" .. item.project else ""
    return item.repo .. project .. " #" .. item.number .. " " .. pr.title .. " " .. (pr.author and pr.author.login or "")
  end,
  detail = detail,
  open = function()
    ppm.command("actions")
    return true
  end,
})
