--!strict
-- Helpers for the tests. `fake()` stands in for every program ppm would start,
-- so that tests say what was asked for and decide how it went.

local support = {}

local function show(value: unknown): string
  if type(value) == "string" then
    return string.format("%q", value)
  elseif type(value) ~= "table" then
    return tostring(value)
  end
  local parts = {}
  for key, item in value :: { [unknown]: unknown } do
    table.insert(parts, tostring(key) .. "=" .. show(item))
  end
  table.sort(parts)
  return "{" .. table.concat(parts, ", ") .. "}"
end

-- Equality of values, tables by content.
function support.eq(actual: unknown, expected: unknown)
  if show(actual) ~= show(expected) then
    error("expected " .. show(expected) .. ", got " .. show(actual), 2)
  end
end

type Done = (boolean, string, string) -> ()

export type Fake = {
  ran: { string }, -- command lines given to ppm.run
  flashed: { string },
  spawned: { { line: string, done: Done } },
  -- Complete the oldest background command, which must be `line`.
  finish: (line: string, ok: boolean, out: string?) -> (),
}

function support.fake(): Fake
  local fake = { ran = {}, flashed = {}, spawned = {} } :: Fake
  function fake.finish(line, ok, out)
    local job = table.remove(fake.spawned, 1)
    if not job or job.line ~= line then
      error("expected " .. show(line) .. " to be running, got " .. show(job and job.line), 2)
    end
    job.done(ok, out or "", if ok then "" else "boom")
  end
  local api = ppm :: any
  api.getenv = function()
    return nil
  end
  api.try = function()
    return true, "", ""
  end
  api.prompt = function()
    return "fix it"
  end
  api.flash = function(text: string)
    table.insert(fake.flashed, text)
  end
  api.run = function(argv: { string })
    table.insert(fake.ran, table.concat(argv, " "))
    return true
  end
  api.spawn = function(argv: { string }, done: Done)
    table.insert(fake.spawned, { line = table.concat(argv, " "), done = done })
  end
  return fake
end

return support
