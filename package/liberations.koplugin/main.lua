--[[
Opens library loans in KOReader, and closes them when they end. The library itself is in the menu.
]]
local DocumentRegistry = require("document/documentregistry")
local InfoMessage = require("ui/widget/infomessage")
local Library = require("liberations_library")
local LoanDocument = require("liberations_document")
local Program = require("liberations_program")
local UIManager = require("ui/uimanager")
local WidgetContainer = require("ui/widget/container/widgetcontainer")
local _ = require("gettext")

LoanDocument:register(DocumentRegistry)

-- Left to KOReader, the library would come last, on the menu's second page.
for _i, name in ipairs{ "ui/elements/filemanager_menu_order", "ui/elements/reader_menu_order" } do
    local main = require(name).main
    if main[1] ~= "liberations" then table.insert(main, 1, "liberations") end
end

local Liberations = WidgetContainer:extend{
    name = "liberations",
    is_doc_only = false,
}

function Liberations:init()
    self.check = function() self:closeIfEnded() end
    self.ui.menu:registerToMainMenu(self)
end

function Liberations:addToMainMenu(menu_items)
    menu_items.liberations = {
        text = _("Library"),
        callback = function() Library:new{ ui = self.ui }:open() end,
    }
end

-- The timer stops while the Kindle sleeps, so it's also checked on waking.
function Liberations:closeIfEnded()
    UIManager:unschedule(self.check)
    local document = self.ui.document
    if not document or not document.loan then return end
    local status, problem = Program.ask("status", document.file)
    if status and not status.ended then
        if type(status["until"]) == "number" then -- otherwise it's a book to keep
            UIManager:scheduleIn(math.min(status["until"] - status.now, 3600), self.check)
        end
        return
    end
    self.ui:onHome()
    UIManager:show(InfoMessage:new{
        text = problem and problem.message or _("This loan has ended. Your highlights and notes are kept."),
    })
end

Liberations.onReaderReady = Liberations.closeIfEnded
Liberations.onResume = Liberations.closeIfEnded

function Liberations:onCloseWidget()
    UIManager:unschedule(self.check)
end

return Liberations
