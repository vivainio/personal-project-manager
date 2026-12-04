-- The `repos` view: your GitHub repositories and where they are cloned.

local lib = ppm.lib
local view: View
type RepoItem = RepoContext & { id: string, kind: "repo", url: string, info: GhRepo }

local CACHE = "ppm.repos"
local FIELDS = "nameWithOwner,description,url,isPrivate,isFork,isArchived,pushedAt"

local repos: { GhRepo } = {}
local show_forks = false
local fetching = false
local problem: string? = nil
local pulls: { [string]: FetchState } = {}

local function items(): { RepoItem }
  local list: { RepoItem } = {}
  for _, repo in repos do
    if show_forks or not repo.isFork then
      table.insert(list, lib.repo_fields({
        id = repo.nameWithOwner,
        kind = "repo",
        url = repo.url,
        info = repo,
      }, repo.nameWithOwner))
    end
  end
  return list
end

local function update()
  view.title = if fetching then "repos (fetching…)" else "repos"
  view:set(items())
  -- Show the state of existing clones in the list.
  for _, item in view.items do
    if item.cloned then
      lib.status(item.dir, {}, function()
        view:refresh(item.id)
      end)
    end
  end
end

local function owners_key()
  return table.concat(ppm.settings.orgs, ",")
end

local function fetch()
  if fetching then
    return
  end
  fetching, problem, pulls = true, nil, {}
  local owners = { "" }
  for _, org in ppm.settings.orgs do
    table.insert(owners, org)
  end
  local found: { GhRepo } = {}
  local left = #owners
  for _, owner in owners do
    local argv = { "gh", "repo", "list" }
    if owner ~= "" then
      table.insert(argv, owner)
    end
    for _, arg in { "--limit", "1000", "--json", FIELDS } do
      table.insert(argv, arg)
    end
    ppm.spawn(argv, function(ok, out, err)
      if ok then
        for _, repo in ppm.json(out) do
          table.insert(found, repo)
        end
      else
        problem = lib.oneline(err)
      end
      left -= 1
      if left > 0 then
        return
      end
      fetching = false
      -- Keep what we had if any owner failed.
      if problem then
        ppm.message(problem)
      else
        table.sort(found, function(a: GhRepo, b: GhRepo)
          return (a.pushedAt or "") > (b.pushedAt or "")
        end)
        repos = found
        ppm.set(CACHE, ppm.to_json({ owners = owners_key(), at = ppm.now(), repos = repos }))
      end
      update()
    end)
  end
  update()
end

local function row(item: RepoItem): { Cell }
  local repo = item.info
  local name: { Span } = { { text = repo.nameWithOwner, match = true } }
  if repo.isPrivate then
    table.insert(name, { text = " private", dim = true })
  end
  if repo.isFork then
    table.insert(name, { text = " fork", dim = true })
  end
  if repo.isArchived then
    table.insert(name, { text = " archived", dim = true })
  end
  local clone: { Span } = {}
  if item.cloned then
    local expected = item.dir == lib.expected_path(item.name)
    table.insert(clone, { text = "✓", fg = if expected then "green" else "yellow" })
    local state = lib.states[item.dir]
    if state and state.status then
      for _, span in lib.summary(state.status) do
        table.insert(clone, span)
      end
    end
  end
  local pushed = repo.pushedAt and ppm.parse_time(repo.pushedAt)
  return { name, { text = lib.age(pushed), dim = true }, clone }
end

local function pull_section(item: RepoItem): Section
  local state = pulls[item.repo]
  if state == nil then
    return { title = "pull requests", lines = { { text = "enter: show open pull requests", dim = true } } }
  elseif state.loading then
    return { title = "pull requests", lines = { "loading…" } }
  elseif state.error then
    return { title = "pull requests", lines = { { text = state.error, fg = "red" } } }
  elseif #state.data == 0 then
    return { title = "pull requests", lines = { { text = "none open", dim = true } } }
  end
  local rows: { Row } = {}
  local open: { GhPr } = state.data
  for _, pr in open do
    local author = pr.author and pr.author.login or "ghost"
    table.insert(rows, {
      id = tostring(pr.number),
      filter = pr.title .. " " .. author,
      item = { kind = "pr", number = pr.number, url = pr.url },
      cells = {
        { text = "#" .. pr.number, fg = "cyan" },
        { text = lib.age(ppm.parse_time(pr.createdAt)), dim = true },
        { text = pr.title, match = true },
        { text = author, dim = true },
      },
    })
  end
  return { id = "pulls", title = "pull requests (" .. #rows .. ")", columns = { 6, 4, "fill", "20%" } :: { any }, rows = rows }
end

local function detail(item: RepoItem): { Section }
  local repo = item.info
  if item.cloned then
    lib.status(item.dir, { urgent = true }, function()
      view:refresh(item.id)
    end)
  end
  local about: { Cell } = {
    repo.description or "",
    { text = repo.url, dim = true },
    if item.cloned
      then { text = "cloned in " .. lib.tilde(item.dir), fg = "green" }
      else { text = "not cloned; would go to " .. lib.tilde(item.dir), dim = true },
  }
  if problem then
    table.insert(about, 1, { text = problem, fg = "red" })
  end
  return { { title = item.repo, lines = about }, pull_section(item) }
end

view = ppm.view("repos", {
  split = 55,
  columns = { "fill", 4, "30%" } :: { any },
  load = function(self: View)
    local cached = ppm.get(CACHE)
    local cache = cached and ppm.json(cached)
    local usable = cache and cache.owners == owners_key()
    if usable then
      repos = cache.repos
    end
    update()
    if not usable or ppm.now() - cache.at > 86400 then
      fetch()
    end
    lib.scan(update)
  end,
  reload = function()
    fetch()
    lib.scan(update)
  end,
  -- After an action only the clones can have changed.
  after = function()
    lib.scan(update)
  end,
  row = row,
  filter = function(item: RepoItem)
    -- `@name` narrows to a project.
    return item.repo .. (if item.project then " @" .. item.project else "")
  end,
  detail = detail,
  open = function(item: RepoItem)
    lib.show_pulls(item)
    return true
  end,
})

function lib.toggle_forks()
  show_forks = not show_forks
  update()
end

-- Load the selected repository's pull requests; once there, move into them.
function lib.show_pulls(ctx)
  local repo = ctx and ctx.repo
  if not repo then
    return
  end
  local state = pulls[repo]
  if state and not state.error then
    ppm.command("next_pane")
    return
  end
  pulls[repo] = { loading = true }
  view:refresh(repo)
  local fields = "number,title,author,url,createdAt"
  lib.fetch_json({ "gh", "pr", "list", "--repo", repo, "--json", fields }, { urgent = true }, function(result)
    pulls[repo] = result
    view:refresh(repo)
  end)
end
