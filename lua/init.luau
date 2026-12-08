-- ppm configuration, in Luau. The built-in views, actions and key bindings are
-- already loaded (`ppm --print-defaults` shows them); put your changes here.

ppm.setup({
  -- jira_db = "~/jira/zaira.db",  -- defaults to the PPM cache
  -- repos_root = "~/r",          -- clones go to repos_root/<project>/<name>
  -- orgs = { "myorg" },          -- listed in addition to your own repositories
  -- projects = { foo = { "foo-" } },  -- by repository name prefix
})

-- An action: `on` is "dir", "branch", "file", "repo" or "pr". Re-using a key
-- replaces the earlier action. `run` is a shell command or a function.
--
-- ppm.action({ on = "dir", key = "e", label = "helix", run = "hx ." })
--
-- ppm.action({
--   on = "branch", key = "d", label = "diff against main", pause = true,
--   run = function(ctx) return ppm.run({ "git", "diff", "main..." .. ctx.branch }) end,
-- })

-- A group has `actions` instead of `run`, and groups can hold groups. Declaring
-- a group that exists, such as the built-in "claude" on `c`, adds to it.
--
-- ppm.action({ on = "dir", key = "g", label = "git", actions = {
--   { key = "f", label = "fetch", run = "git fetch", pause = true },
--   { key = "l", label = "log", run = "git log" },
-- } })

-- Keys. Bind a command, a function, "entry:<keys>" (run that menu entry
-- directly, "entry:cb" for one in a group) or false to unbind.
--
-- ppm.bind("dirs", "ctrl-w", "entry:w")
-- ppm.bind("dirs", "ctrl-e", function(ctx) ppm.run({ "hx", ctx.dir }) end,
--   { terminal = true, button = "edit" })

-- Entries computed each time a menu opens, here one per `just` recipe:
--
-- ppm.provider("dir", function(ctx)
--   local entries = {}
--   local ok, out = pcall(ppm.capture, { "just", "--summary" })
--   if ok then
--     for recipe in out:gmatch("%S+") do
--       table.insert(entries, {
--         label = "just " .. recipe,
--         pause = true,
--         run = function() return ppm.run({ "just", recipe }) end,
--       })
--     end
--   end
--   return entries
-- end)

-- A view of your own: a list on the left, sections about the selection on the right.
--
-- ppm.view("worktrees", {
--   load = function(view)
--     ppm.spawn({ "git", "-C", ppm.expand("~/r/myrepo"), "worktree", "list" }, function(_, out)
--       local items = {}
--       for path in out:gmatch("([^%s]+)[^\n]*\n") do
--         table.insert(items, { id = path, kind = "dir", dir = path, name = ppm.lib.basename(path) })
--       end
--       view:set(items)
--     end)
--   end,
--   row = function(item) return { item.dir } end,
--   detail = function(item) return { { title = item.name, lines = { item.dir } } } end,
-- })

-- Change a built-in view by wrapping its functions:
--
-- local row = ppm.views.dirs.row
-- ppm.views.dirs.row = function(item) return row(item) end

-- ppm.remove("dir", "t")   -- drop one built-in
-- ppm.clear("branch")      -- drop all of a kind (no argument: everything)

-- Every plugins/*.luau next to this file is loaded before it, in name order, so
-- a view of your own can live in a file by itself.
--
-- Split into modules with require("./other"), resolved next to the file.
