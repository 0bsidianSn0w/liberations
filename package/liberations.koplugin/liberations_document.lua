--[[
A library loan, as KOReader sees it: an ordinary book that is only readable in memory.

self.file stays the encrypted loan, so that its settings, history and highlights go with that.
The reading engine is given a copy that the liberations program unlocks in memory.
]]
local CreDocument = require("document/credocument")
local InfoMessage = require("ui/widget/infomessage")
local Program = require("liberations_program")
local UIManager = require("ui/uimanager")
local ffi = require("ffi")
local _ = require("gettext")
require("ffi/posix_h")

-- The engine keeps parts of the book's text in its cache, so for a loan that is in memory too.
local CACHE_SIZE = 32 * 1024 * 1024

local LoanDocument = CreDocument:extend{
    provider = "liberations",
    provider_name = _("Library loan"),
}

-- KOReader follows a failure with a message that it can't open this kind of file, which is wrong.
local function explain(message)
    UIManager:nextTick(function()
        local top = UIManager:getTopmostVisibleWidget()
        if top and top.text == _("No reader engine for this file or invalid file.") then
            UIManager:close(top)
        end
        UIManager:show(InfoMessage:new{ text = message })
    end)
end

function LoanDocument:init()
    local loan, problem = Program.ask("unlock", tostring(ffi.C.getpid()), self.file)
    if not loan then
        explain(problem.message)
        error("can't open this loan: " .. problem.error, 0)
    end
    self.loan = loan
    local ok, err = pcall(CreDocument.init, self)
    if not ok then
        Program.ask("lock", loan.folder)
        error(err, 0)
    end
end

function LoanDocument:loadDocument(full_document)
    if self._loaded then return true end
    if full_document ~= false then
        local factor = G_reader_settings:readSetting("cre_storage_size_factor") or 40
        self.cache_in_memory = true
        self:engineInit().initCache(self.loan.folder .. "/cache", CACHE_SIZE, true, factor)
    end
    local file = self.file
    self.file = self.loan.book
    local ok, loaded = pcall(CreDocument.loadDocument, self, full_document)
    self.file = file
    -- The engine has it open now, and doesn't need it to have a name any more.
    os.remove(self.loan.book)
    if not ok then error(loaded, 0) end
    return loaded
end

function LoanDocument:close()
    CreDocument.close(self)
    if self.is_open or not self.loan then return end
    -- Only now, because closing a book writes to its cache.
    if self.cache_in_memory then CreDocument.cacheInit() end
    Program.ask("lock", self.loan.folder)
    self.loan = nil
end

-- KOReader makes plugins afresh each time a book is opened or closed, but has one registry.
function LoanDocument:register(registry)
    if registry:getProviderFromKey(self.provider) then return end
    registry:addProvider("loan", "application/x-liberations-loan", self, 100)
end

return LoanDocument
