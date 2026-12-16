--[[
Lets KOReader start with a library loan, such as the last book read. Plugins are only loaded
once the first book is open, and that is too late to say how to open it.
]]
if (G_reader_settings:readSetting("plugins_disabled") or {}).liberations then return end

local path = package.path
package.path = "plugins/liberations.koplugin/?.lua;" .. path
local ok, LoanDocument = pcall(require, "liberations_document")
package.path = path
if ok then -- otherwise the plugin has been removed
    LoanDocument:register(require("document/documentregistry"))
end
