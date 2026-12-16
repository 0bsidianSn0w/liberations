--[[
The library, in KOReader's own menus: loans, holds, finding books and signing in.
]]
local ButtonDialog = require("ui/widget/buttondialog")
local ConfirmBox = require("ui/widget/confirmbox")
local DataStorage = require("datastorage")
local Device = require("device")
local InfoMessage = require("ui/widget/infomessage")
local InputDialog = require("ui/widget/inputdialog")
local LuaSettings = require("luasettings")
local Menu = require("ui/widget/menu")
local MultiInputDialog = require("ui/widget/multiinputdialog")
local NetworkMgr = require("ui/network/manager")
local Program = require("liberations_program")
local UIManager = require("ui/uimanager")
local lfs = require("libs/libkoreader-lfs")
local util = require("util")
local N_ = require("gettext").ngettext
local T = require("ffi/util").template
local _ = require("gettext")

local DAY = 24 * 60 * 60

local Library = {}

function Library:new(o)
    self.__index = self
    return setmetatable(o, self)
end

local function say(text)
    UIManager:show(InfoMessage:new{ text = text })
end

-- JSON's null is neither nil nor false here.
local function given(value, kind)
    return type(value) == kind and value or nil
end

-- Asks the program something while a message is up. Says so if it goes wrong, unless told not to.
local function ask(message, ...)
    local wait = InfoMessage:new{ text = message, dismissable = false }
    UIManager:show(wait)
    UIManager:forceRePaint()
    local answer, problem = Program.ask(...)
    UIManager:close(wait)
    if problem then say(problem.message) end
    return answer, problem
end

local function title_of(book)
    if book.author == "" then return book.title end
    return T(_("%1 by %2"), book.title, book.author)
end

local function time_left(loan)
    if loan.hold then return _("On hold") end
    local ends = given(loan["until"], "number")
    if not ends then return "" end
    local days = math.ceil((ends - os.time()) / DAY)
    if days <= 0 then return _("Ended") end
    return T(N_("1 day left", "%1 days left", days), days)
end

function Library:open()
    NetworkMgr:runWhenOnline(function()
        local cards = Program.ask("cards")
        if cards and #cards > 0 then
            self:showBooks()
        else
            self:signIn()
        end
    end)
end

-- Replaces the list that's on screen, so there is only ever one to go back from.
function Library:show(menu)
    if self.menu then UIManager:close(self.menu) end
    self.menu = Menu:new{
        title = menu.title,
        item_table = menu.items,
        is_borderless = true,
        is_popout = false,
        title_bar_fm_style = true,
        items_per_page = 10,
        onReturn = menu.back,
        -- KOReader's own way closes the list after every choice.
        onMenuSelect = function(_menu, item)
            if item.callback then item.callback() end
            return true
        end,
    }
    if menu.back then
        table.insert(self.menu.paths, true) -- which makes the way back appear
        self.menu:updateItems()
    end
    UIManager:show(self.menu)
end

function Library:signIn()
    local dialog
    dialog = MultiInputDialog:new{
        title = _("Sign in to BorrowBox"),
        fields = {
            { hint = _("Library, as in library.borrowbox.com"), text = self.tried and self.tried.library },
            { hint = _("Library card number"), text = self.tried and self.tried.number },
            { hint = _("PIN"), text_type = "password" },
        },
        buttons = { {
            { text = _("Cancel"), id = "close", callback = function() UIManager:close(dialog) end },
            { text = _("Sign in"), is_enter_default = true, callback = function()
                local library, number, pin = unpack(dialog:getFields())
                if library == "" or number == "" then return end
                UIManager:close(dialog)
                self.tried = { library = library, number = number }
                local wait = InfoMessage:new{ text = _("Signing in…"), dismissable = false }
                UIManager:show(wait)
                UIManager:forceRePaint()
                local card, problem = Program.tell({ number = number, pin = pin }, "signin", library)
                UIManager:close(wait)
                if card then
                    self:showBooks()
                else
                    self:signIn()
                    say(problem.message)
                end
            end },
        } },
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

function Library:showBooks()
    local cards = Program.ask("cards") or {}
    local items = {
        { text = _("Find a book"), bold = true, callback = function() self:chooseCard(cards, self.find) end },
    }
    for _i, card in ipairs(cards) do
        local loans = ask(T(_("Getting your books from %1…"), card.library), "loans", tostring(card.id))
        for _j, loan in ipairs(loans or {}) do
            table.insert(items, {
                text = title_of(loan.book),
                mandatory = time_left(loan),
                callback = function() self:showLoan(card, loan) end,
            })
        end
    end
    if #items == 1 then
        table.insert(items, { text = _("Nothing borrowed at the moment"), dim = true })
    end
    table.insert(items, { text = _("Library cards"), bold = true, callback = function() self:showCards() end })
    self:show{ title = _("Library"), items = items }
end

function Library:chooseCard(cards, act)
    if #cards == 1 then return act(self, cards[1]) end
    local dialog
    local buttons = {}
    for _i, card in ipairs(cards) do
        table.insert(buttons, { { text = card.library, callback = function()
            UIManager:close(dialog)
            act(self, card)
        end } })
    end
    dialog = ButtonDialog:new{ title = _("Which library?"), buttons = buttons }
    UIManager:show(dialog)
end

function Library:showCards()
    local items = {}
    for _i, card in ipairs(Program.ask("cards") or {}) do
        table.insert(items, { text = card.library, mandatory = _("Sign out"), callback = function()
            UIManager:show(ConfirmBox:new{
                text = T(_("Sign out of %1? Books you have borrowed stay borrowed."), card.library),
                ok_text = _("Sign out"),
                ok_callback = function()
                    ask(_("Signing out…"), "signout", tostring(card.id))
                    self:showCards()
                end,
            })
        end })
    end
    table.insert(items, { text = _("Add a card"), bold = true, callback = function() self:signIn() end })
    self:show{ title = _("Library cards"), items = items, back = function() self:showBooks() end }
end

function Library:find(card)
    local dialog
    dialog = InputDialog:new{
        title = T(_("Find a book at %1"), card.library),
        input = self.words,
        input_hint = _("Title, author or series"),
        buttons = { {
            { text = _("Cancel"), id = "close", callback = function() UIManager:close(dialog) end },
            { text = _("Search"), is_enter_default = true, callback = function()
                self.words = dialog:getInputText()
                UIManager:close(dialog)
                self:showResults(card, {}, 0)
            end },
        } },
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

function Library:showResults(card, items, offset)
    local page = ask(_("Searching…"), "search", tostring(card.id), tostring(offset), self.words)
    if not page then return end
    local first = #items + 1
    for _i, book in ipairs(page.books) do
        -- Only what can be read here, rather than disappointing people after they borrow it.
        if book.readable then
            table.insert(items, {
                text = title_of(book),
                mandatory = book.available and _("Available") or _("On loan"),
                callback = function() self:showBook(card, book) end,
            })
        end
    end
    offset = offset + #page.books
    if #items == 0 then
        table.insert(items, { text = _("No books found"), dim = true })
    end
    if #page.books > 0 and offset < page.total then
        local more = { text = _("More books"), bold = true }
        more.callback = function()
            table.remove(items)
            self:showResults(card, items, offset)
        end
        table.insert(items, more)
    end
    items.current = nil
    self:show{ title = _("Find a book"), items = items, back = function() self:showBooks() end }
    self.menu:switchItemTable(nil, items, first)
end

function Library:showBook(card, book)
    local dialog
    local action
    if book.available then
        action = { text = _("Borrow"), callback = function()
            UIManager:close(dialog)
            if ask(_("Borrowing…"), "borrow", tostring(card.id), book.id) == nil then return end
            self:showBooks()
            say(_("Borrowed. Choose it in the list to read it."))
        end }
    else
        action = { text = _("Place a hold"), callback = function()
            UIManager:close(dialog)
            if ask(_("Placing a hold…"), "hold", tostring(card.id), book.id) == nil then return end
            self:showBooks()
        end }
    end
    local expected = not book.available and given(book.expected, "number")
    local title = title_of(book)
    if expected then title = title .. "\n" .. T(_("Expected back on %1"), os.date("%d/%m/%Y", expected)) end
    dialog = ButtonDialog:new{
        title = title,
        buttons = { { { text = _("Cancel"), callback = function() UIManager:close(dialog) end }, action } },
    }
    UIManager:show(dialog)
end

-- Where a loan was downloaded to, if it's still there.
function Library:fileOf(card, loan)
    local files = LuaSettings:open(DataStorage:getSettingsDir() .. "/liberations.lua")
    local path = files:readSetting(card.id .. "/" .. loan.id)
    return path and lfs.attributes(path, "mode") == "file" and path or nil, files
end

function Library:showLoan(card, loan)
    local dialog
    local function button(text, act)
        return { text = text, callback = function()
            UIManager:close(dialog)
            act()
        end }
    end
    local file = self:fileOf(card, loan)
    local rows = {}
    if loan.hold then
        table.insert(rows, { button(_("Cancel the hold"), function() self:giveBack(card, loan) end) })
    else
        if loan.book.readable then
            table.insert(rows, { button(file and _("Read") or _("Download and read"), function()
                self:read(card, loan)
            end) })
        end
        if loan.renewals > 0 then
            table.insert(rows, { button(_("Renew"), function() self:renew(card, loan) end) })
        end
        table.insert(rows, { button(_("Return"), function() self:giveBack(card, loan) end) })
    end
    table.insert(rows, { button(_("Close"), function() end) })
    dialog = ButtonDialog:new{ title = title_of(loan.book) .. "\n" .. time_left(loan), buttons = rows }
    UIManager:show(dialog)
end

function Library:download(card, loan)
    local file, files = self:fileOf(card, loan)
    if not file then
        local folder = (G_reader_settings:readSetting("home_dir") or Device.home_dir or ".") .. "/Library books"
        util.makePath(folder)
        local name = util.getSafeFilename(loan.book.title, folder, 100)
        file = folder .. "/" .. name .. ".loan"
        if lfs.attributes(file) then file = ("%s/%s (%s).loan"):format(folder, name, loan.id) end
    end
    local done, problem = ask(_("Downloading…"), "download", tostring(card.id), loan.id, file)
    if done == nil then return nil, problem end
    files:saveSetting(card.id .. "/" .. loan.id, file):flush()
    return file
end

function Library:read(card, loan)
    local file = self:fileOf(card, loan) or self:download(card, loan)
    if not file then return end
    UIManager:close(self.menu)
    if self.ui.document then
        self.ui:switchDocument(file)
    else
        self.ui:openFile(file)
    end
end

function Library:renew(card, loan)
    if ask(_("Renewing…"), "renew", tostring(card.id), loan.id) == nil then return end
    -- The end date is inside the book, so the one here would still end on the old day.
    local problem
    if self:fileOf(card, loan) then problem = select(2, self:download(card, loan)) end
    self:showBooks()
    if problem then say(_("Renewed, but the new copy didn't download.") .. "\n" .. problem.message) end
end

function Library:giveBack(card, loan)
    local open = self.ui.document and self.ui.document.file
    if open and open == self:fileOf(card, loan) then
        return say(_("You're reading this book. Close it first."))
    end
    local question = loan.hold and _("Cancel the hold on %1?") or _("Return %1?")
    UIManager:show(ConfirmBox:new{
        text = T(question, loan.book.title),
        ok_text = loan.hold and _("Cancel the hold") or _("Return"),
        cancel_text = _("Keep"),
        ok_callback = function()
            local file, files = self:fileOf(card, loan)
            local done
            if file then -- it can only be returned the way it was downloaded
                done = ask(_("Returning…"), "return", file)
            else
                done = ask(_("One moment…"), "cancel", tostring(card.id), loan.id)
            end
            if done == nil then return end
            files:delSetting(card.id .. "/" .. loan.id):flush()
            self:showBooks()
        end,
    })
end

return Library
