-- Key bindings: ppm.bind(mode or modes, key, command | function | "entry:<key>" | false, options)
--
-- Modes, narrowest first:
--   "<view>"            the list of a view: dirs, repos, prs, sessions, jobs, jira
--   "<view>.<section>"  a section of its detail pane, e.g. dirs.branches
--   "list", "sections"  every list, every section
--   "global"            both of the above
--   "picker", "pager", "menu", "menu_filter", "section_filter"
-- Footer buttons appear in the order they are first bound.

local lib = ppm.lib
local bind = ppm.bind

bind("global", "up", "up")
bind("global", "down", "down")
bind("global", "pageup", "page_up")
bind("global", "pagedown", "page_down")
bind("global", "ctrl-p", "up")
bind("global", "ctrl-n", "down")
bind("global", "ctrl-k", "up")
bind("global", "ctrl-j", "down")
bind("global", "f1", "view:dirs")
bind("global", "f2", "view:repos")
bind("global", "f3", lib.open_my_prs)
bind("global", "f4", "view:sessions")
bind("global", "f5", "view:jobs")
bind("global", "f6", "view:jira")

-- Lists: other characters type into the filter. --------------------------------
bind("list", "ctrl-a", "actions", { button = "actions" })
bind("list", "space", "actions", { help = "space actions" })
bind("list", "rightclick", "actions")
bind("list", "enter", "open", { help = "enter open" })
bind("list", "right", "next_pane")
bind("list", "tab", "next_pane")
bind("list", "shift-tab", "prev_pane")
bind("list", "esc", "back", { help = "esc clear/back" })
bind("list", "ctrl-u", "clear_filter")

bind("dirs", "ctrl-t", lib.toggle_pin, { button = "pin", help = "^t pin" })
bind("dirs", "ctrl-y", lib.copy("dir"), { button = "copy" })
bind("dirs", "doubleclick", "actions")

bind("repos", "tab", lib.show_pulls, { button = "PRs", help = "enter/tab PRs" })
bind("repos", "ctrl-f", lib.toggle_forks, { button = "forks", help = "^f forks" })
bind("repos", "ctrl-r", "reload", { button = "refresh" })
bind("repos", "ctrl-y", lib.copy("url"), { button = "copy URL" })
bind("repos", "doubleclick", "open")

bind("prs", "ctrl-r", "reload", { button = "refresh" })
bind("prs", "ctrl-y", lib.copy("url"), { button = "copy URL" })
bind("prs", "doubleclick", "actions")

bind("sessions", "ctrl-r", "reload", { button = "refresh" })
bind("sessions", "ctrl-y", lib.copy("id"), { button = "copy id" })
bind("sessions", "doubleclick", "actions")

bind("jira", "ctrl-r", "reload", { button = "refresh" })
bind("jira", "ctrl-y", lib.copy("url"), { button = "copy URL" })
bind("jira", "doubleclick", "open")

bind("list", "ctrl-r", "reload")
bind("list", "ctrl-o", "cd", { button = "cd" })

for _, mode in { "dirs", "dirs.branches", "dirs.changes" } do
  bind(mode, "ctrl-f", lib.find_file, mode == "dirs" and { button = "files", help = "^f files" } or nil)
end

-- Sections: plain characters are hotkeys. ---------------------------------------
bind("sections", "ctrl-a", "actions", { button = "actions" })

bind("dirs.branches", "enter", lib.show_log, { button = "log", help = "enter log" })
bind("dirs.branches", "doubleclick", lib.show_log)
bind("dirs.branches", "s", lib.switch_here, { button = "switch", help = "s switch" })
bind("dirs.branches", "y", lib.copy("branch"), { button = "copy", help = "y copy" })

bind("dirs.changes", "enter", lib.show_diff, { button = "diff", help = "enter diff" })
bind("dirs.changes", "doubleclick", lib.show_diff)
bind("dirs.changes", "y", lib.copy("file"), { button = "copy", help = "y copy" })

bind("repos.pulls", "enter", "actions")
bind("repos.pulls", "doubleclick", "actions")

bind("sections", "y", lib.copy("url", "branch", "file"))
bind("sections", "rightclick", "actions")
bind("sections", "a", "actions", { help = "a actions" })
bind("sections", "space", "actions")
bind("sections", "/", "filter", { help = "/ filter" })
bind("sections", "k", "up")
bind("sections", "j", "down")
bind("sections", "tab", "next_pane", { help = "tab next" })
bind("sections", "shift-tab", "prev_pane")
bind("sections", "esc", "back", { help = "esc back" })
bind("sections", "left", "back")
bind("sections", "h", "back")
bind("sections", "r", "reload")
bind("sections", "o", "cd", { help = "o cd" })
bind("sections", "ctrl-o", "cd", { button = "cd" })
bind("sections", "q", "quit")

bind("global", "ctrl-g", "next_view", { button = "next view" })
bind("global", "ctrl-c", "quit", { button = "quit" })

-- Typing a section's filter. ----------------------------------------------------
bind("section_filter", "enter", "confirm", { help = "enter keep" })
bind("section_filter", "tab", "confirm")
bind("section_filter", "esc", "back", { button = "cancel", help = "esc cancel" })
bind("section_filter", "ctrl-u", "clear_filter", { help = "^u clear" })

-- File picker: type to search. --------------------------------------------------
bind("picker", "enter", "confirm", { help = "enter view" })
bind("picker", "doubleclick", "confirm")
bind("picker", "space", "actions", { button = "actions", help = "space actions" })
bind("picker", "ctrl-a", "actions")
bind("picker", "rightclick", "actions")
bind("picker", "esc", "back", { button = "close", help = "esc clear/close" })
bind("picker", "up", "up")
bind("picker", "down", "down")
bind("picker", "ctrl-p", "up")
bind("picker", "ctrl-n", "down")
bind("picker", "ctrl-k", "up")
bind("picker", "ctrl-j", "down")
bind("picker", "pageup", "page_up")
bind("picker", "pagedown", "page_down")
bind("picker", "ctrl-u", "clear_filter")
bind("picker", "ctrl-o", "cd", { button = "cd" })

-- Full-screen text. -------------------------------------------------------------
bind("pager", "esc", "back", { button = "back", help = "q back" })
bind("pager", "q", "back")
bind("pager", "rightclick", "back")
bind("pager", "up", "up")
bind("pager", "k", "up", { help = "j/k scroll" })
bind("pager", "down", "down")
bind("pager", "j", "down")
bind("pager", "pageup", "page_up")
bind("pager", "b", "page_up")
bind("pager", "pagedown", "page_down", { help = "space/b page" })
bind("pager", "space", "page_down")
bind("pager", "home", "top")
bind("pager", "g", "top", { help = "g/G ends" })
bind("pager", "end", "bottom")
bind("pager", "G", "bottom")

-- Action menu: an entry's own key runs it, or opens its group. -------------------
local menus = { "menu", "menu_filter" }
bind(menus, "esc", "back", { button = "close", help = "esc close" })
bind(menus, "enter", "confirm", { help = "enter run" })
bind(menus, "up", "up")
bind(menus, "down", "down")
bind("menu", "right", "open")
bind("menu", "left", "back")
bind("menu", "backspace", "back")
bind("menu", "/", "filter", { help = "/ filter" })
bind("menu_filter", "ctrl-u", "clear_filter")
