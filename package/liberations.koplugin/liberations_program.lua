--[[
Runs the liberations program, and reads its answers.
]]
local json = require("json")
local util = require("util")
local _ = require("gettext")

local folder = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local Program = { path = folder .. "/liberations" }
-- The app brings its own, which KPM and USB put in different places.
for _i, app in ipairs{ "/mnt/us/liberations/app", "/mnt/us/kmc/kpm/packages/liberations" } do
    if not util.fileExists(Program.path) then Program.path = app .. "/liberations" end
end

local function read_answer(text)
    local ok, answer = pcall(json.decode, text)
    if not ok or answer == nil then
        answer = { error = "no-answer", message = _("Liberations isn't working. Try installing it again.") }
    end
    if type(answer) == "table" and answer.error then return nil, answer end
    return answer
end

-- The answer, or nil with { error = a name, message = what to tell people }.
function Program.ask(...)
    local pipe = io.popen(util.shell_escape({ Program.path, ... }) .. " </dev/null")
    local text = pipe and pipe:read("*a") or ""
    if pipe then pipe:close() end
    return read_answer(text)
end

-- The same, but also tells the program something that others mustn't see, such as a PIN. The
-- command line is visible to every other program.
function Program.tell(secret, ...)
    local answer = os.tmpname()
    local pipe = io.popen(util.shell_escape({ Program.path, ... }) .. " >" .. answer, "w")
    if pipe then
        pipe:write(json.encode(secret))
        pipe:close()
    end
    local file = io.open(answer)
    local text = file and file:read("*a") or ""
    if file then file:close() end
    os.remove(answer)
    return read_answer(text)
end

return Program
