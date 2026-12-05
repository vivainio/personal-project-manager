-- The `issues` view: open GitHub issues assigned to you. Needs `gh`.

local lib = ppm.lib

local view: View
local fetching = false
local problem: string? = nil
local bodies: { [string]: FetchState } = {} -- by url

-- --8<-- [start:fetch]
local function fetch()
  if fetching then
    return
  end
  fetching, problem, bodies = true, nil, {}
  view.title = "issues (fetching…)"
  view:set(view.items) -- redraws the tab title; the old list stays meanwhile
  local argv = { "gh", "search", "issues", "--assignee", "@me", "--state", "open", "--limit", "100",
    "--json", "number,title,repository,url,updatedAt" }
  lib.fetch_json(argv, { key = "issues", urgent = true }, function(result)
    fetching = false
    local items = view.items
    if result.error then
      problem = result.error
      ppm.message(result.error)
    else
      items = {}
      for _, issue in result.data do
        table.insert(items, {
          id = issue.url,
          kind = "issue",
          url = issue.url,
          repo = issue.repository.nameWithOwner,
          number = issue.number,
          title = issue.title,
          updated = ppm.parse_time(issue.updatedAt),
        })
      end
    end
    view.title = if problem then "issues (failed)" else "issues"
    view:set(items)
  end)
end
-- --8<-- [end:fetch]

-- --8<-- [start:detail]
local function load_body(item: any)
  bodies[item.id] = { loading = true }
  local argv = { "gh", "issue", "view", tostring(item.number), "--repo", item.repo, "--json", "body" }
  lib.fetch_json(argv, { key = "issue", urgent = true }, function(result)
    bodies[item.id] = result
    view:refresh(item.id)
  end)
end

local function detail(item: any): { Section }
  local about: { Cell } = { { text = item.title, bold = true }, { text = item.url, dim = true } }
  local sections: { Section } = { { title = item.repo .. " #" .. item.number, lines = about } }
  local state = bodies[item.id]
  -- Ask again while loading: moving on may have dropped the queued request.
  if state == nil or state.loading then
    load_body(item)
  elseif state.error then
    table.insert(about, { text = state.error, fg = "red" })
  else
    table.insert(sections, { title = "description", lines = lib.lines(state.data.body or "") })
  end
  return sections
end
-- --8<-- [end:detail]

view = ppm.view("issues", {
  split = 55,
  columns = { "25%", "fill", 4 } :: { any },
  load = fetch,
  reload = fetch,
  row = function(item): { Cell }
    return {
      { { text = lib.basename(item.repo), match = true }, { text = " #" .. item.number, fg = "cyan" } } :: { Span },
      item.title,
      { text = lib.age(item.updated), dim = true },
    }
  end,
  filter = function(item)
    return item.repo .. " #" .. item.number .. " " .. item.title
  end,
  detail = detail,
  open = function()
    ppm.command("actions")
    return true
  end,
})

ppm.action({
  on = "issue",
  key = "w",
  label = "open in browser",
  run = function(ctx)
    return ppm.run({ "gh", "issue", "view", tostring(ctx.number), "--repo", ctx.repo, "--web" })
  end,
})
ppm.action({
  on = "issue",
  key = "y",
  label = "copy URL",
  inline = true,
  run = function(ctx)
    ppm.copy(ctx.url)
  end,
})

ppm.bind("issues", "ctrl-r", "reload", { button = "refresh" })
ppm.bind("global", "f8", "view:issues")
