--!strict
-- Browse the locally synced Jira snapshot.

local lib = ppm.lib

type Issue = {
  id: string,
  key: string,
  project: string?,
  summary: string?,
  status: string?,
  assignee: string?,
  description: string?,
  url: string?,
}

local sql = [[
SELECT COALESCE(v.url, v.key) AS id, 'jira-issue' AS kind, v.key, v.project, v.summary, v.status, v.assignee, v.url, i.description
FROM v_issues AS v
JOIN issues AS i ON i.key = v.key
ORDER BY v.updated DESC, v.key
]]

local fetching = false
local order: ListOrder

local function database(): string
  local configured = ppm.settings.jira_db
  local cache = ppm.getenv(if ppm.windows then "LOCALAPPDATA" else "XDG_CACHE_HOME")
  local cache_dir = if cache and cache ~= "" then cache else "~/.cache"
  return ppm.expand(if configured and configured ~= "" then configured else cache_dir .. "/ppm/zaira.db")
end

local function fail(view: View, err: string, out: string, fallback: string)
  view.title = "jira (failed)"
  view:set(view.items)
  local message = lib.oneline(if err ~= "" then err else out)
  ppm.message(if message:match("%S") then message else fallback)
end

local function load(view: View, path: string?)
  if fetching then
    return
  end
  fetching = true
  view.title = "jira (loading…)"
  view:set(view.items)
  local argv = { "zaira", "db", "query", "--format", "json", "--db", path or database(), sql }
  ppm.spawn(argv, function(ok, out, err)
    fetching = false
    if ok then
      local parsed, items = pcall(ppm.json, out)
      if parsed and type(items) == "table" then
        view.title = "jira"
        order.set(items)
        return
      end
      err = "zaira db query returned invalid JSON"
    end
    fail(view, err, out, "zaira db query failed")
  end, { urgent = true })
end

local function refresh(view: View)
  if fetching then
    return
  end
  fetching = true
  view.title = "jira (syncing…)"
  view:set(view.items)
  local path = database()
  ppm.spawn({
    "zaira", "db", "sync", "--db", path, "--name", "my-open-issues",
    "--jql", "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC",
  }, function(ok, out, err)
    fetching = false
    if ok then
      load(view, path)
    else
      fail(view, err, out, "zaira db sync failed")
    end
  end, { urgent = true })
end

local function description(issue: Issue): string
  return if issue.description and issue.description ~= "" then issue.description else "No description"
end

local view = ppm.view("jira", {
  columns = { 16, "fill", "25%" } :: { any },
  load = function(self: View) load(self) end,
  reload = refresh,
  row = function(issue: Issue): { Cell }
    return {
      { lib.pin_marker(order.pinned(issue.id)), { text = issue.key, fg = "cyan" } } :: { Span },
      issue.summary or "",
      { text = issue.status or "", dim = true },
    }
  end,
  filter = function(issue: Issue)
    return table.concat({ issue.key, issue.project or "", issue.summary or "", issue.status or "", issue.assignee or "" }, " ")
  end,
  detail = function(issue: Issue): { Section }
    local lines: { Cell } = { { text = issue.summary or "", bold = true } }
    for _, value in { issue.status, issue.assignee, issue.url } do
      table.insert(lines, { text = value, dim = true })
    end
    return {
      { title = issue.key, lines = lines },
      { title = "description", lines = lib.lines(description(issue)) },
    }
  end,
  open = function(issue: Issue)
    ppm.pager(issue.key .. " " .. (issue.summary or ""), description(issue))
    return true
  end,
})

order = lib.list_order(view, "jira-issue", {
  { key = "u", label = "last updated" },
  { key = "p", label = "project", value = function(issue: Issue) return issue.project end },
  { key = "s", label = "state", value = function(issue: Issue) return issue.status end },
})
