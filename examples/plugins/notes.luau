-- The `notes` view: Markdown files below ~/notes, with a preview.

local lib = ppm.lib
local root = ppm.expand("~/notes")

-- --8<-- [start:view]
ppm.view("notes", {
  load = function(view)
    local items = {}
    if ppm.is_dir(root) then
      for _, path in ppm.walk(root) do
        if path:match("%.md$") then
          -- A "file" item gets the file actions: view, edit, open, copy path.
          table.insert(items, { id = path, kind = "file", file = path, cwd = root })
        end
      end
    end
    view:set(items)
  end,

  row = function(item)
    return { { text = item.file, match = true } }
  end,

  detail = function(item)
    local ok, out = ppm.try({ "head", "-n", "40", "--", root .. "/" .. item.file })
    return { { title = item.file, lines = if ok then lib.lines(out) else {} } }
  end,

  -- Without this, enter would try to cd.
  open = function()
    ppm.command("actions")
    return true
  end,
})

ppm.bind("global", "f6", "view:notes")
-- --8<-- [end:view]
