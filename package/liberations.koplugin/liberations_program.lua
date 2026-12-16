--[[
Runs the liberations program, which sits beside this file, and reads its answers.
]]
local json = require("json")
local util = require("util")
local _ = require("gettext")

local folder = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local Program = { path = folder .. "/liberations" }

-- The answer, or nil with { error = a name, message = what to tell people }.
function Program.ask(...)
    local pipe = io.popen(util.shell_escape({ Program.path, ... }) .. " </dev/null")
    local text = pipe and pipe:read("*a") or ""
    if pipe then pipe:close() end
    local ok, answer = pcall(json.decode, text)
    if not ok or type(answer) ~= "table" then
        answer = { error = "no-answer", message = _("Liberations isn't working. Try installing it again.") }
    end
    if answer.error then return nil, answer end
    return answer
end

return Program
