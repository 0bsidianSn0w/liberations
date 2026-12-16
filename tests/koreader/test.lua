local work = arg[1]
local ffi = require("ffi")
package.path = work .. "/plugin/?.lua;" .. package.path

local function exists(path)
    return os.execute("test -e '" .. path .. "'") == 0
end
local function count(folder)
    local pipe = io.popen("ls '" .. folder .. "' 2>/dev/null | wc -l")
    local n = tonumber(pipe:read("*a"))
    pipe:close()
    return n
end

-- Stand-ins for the parts of KOReader that the plugin touches.
local shown, ticks, scheduled, caches, engine = {}, {}, {}, {}, {}
local UIManager = {
    show = function(_, w) table.insert(shown, w) end,
    close = function(_, w) if shown[#shown] == w then table.remove(shown) end end,
    nextTick = function(_, f) table.insert(ticks, f) end,
    getTopmostVisibleWidget = function() return shown[#shown] end,
    scheduleIn = function(_, s, f) scheduled[f] = s end,
    unschedule = function(_, f) scheduled[f] = nil end,
}
local Base = {}
function Base:extend(o) self.__index = self return setmetatable(o or {}, self) end
function Base:new(o) o = self:extend(o) if o.init then o:init() end return o end

local cre = { initCache = function(path) table.insert(caches, path) end }
local CreDocument = Base:extend{ refs = 1 }
function CreDocument.cacheInit() cre.initCache("on disk") end
function CreDocument:engineInit() return cre end
function CreDocument:init() self.is_open = true end
function CreDocument:loadDocument()
    engine.file = self.file
    engine.stream = assert(io.open(self.file, "rb"))
    self._loaded = true
    return true
end
function CreDocument:close()
    self.refs = self.refs - 1
    if self.refs > 0 then return end
    engine.cache_when_closed = caches[#caches]
    if engine.stream then engine.stream:close() end
    self.is_open = false
end

local registry = { added = 0, known = {} }
function registry:getProviderFromKey(k) return self.known[k] end
function registry:addProvider(ext, _, p) self.added = self.added + 1; self.known[p.provider] = p; self.ext = ext end

for name, module in pairs{
    ["document/credocument"] = CreDocument,
    ["document/documentregistry"] = registry,
    ["ui/uimanager"] = UIManager,
    ["ui/widget/infomessage"] = Base:extend{},
    ["ui/widget/container/widgetcontainer"] = Base:extend{},
    ["ui/elements/filemanager_menu_order"] = { main = { "history" } },
    ["ui/elements/reader_menu_order"] = { main = { "history" } },
    ["liberations_library"] = Base:extend{},
    ["gettext"] = setmetatable({}, { __call = function(_, s) return s end }),
    ["json"] = { encode = function(t)
        return ('{"number":"%s","pin":"%s"}'):format(t.number, t.pin)
    end, decode = function(s)
        -- Enough for the program's flat answers.
        assert(s:match("^{.*}%s*$"), "not JSON")
        local t = {}
        for k, v in s:gmatch('"([%w_]+)":("[^"]*")') do t[k] = v:sub(2, -2) end
        for k, v in s:gmatch('"([%w_]+)":(%-?%d+)') do t[k] = tonumber(v) end
        for k, v in s:gmatch('"([%w_]+)":(%a+)') do t[k] = v == "true" end
        return t
    end },
    ["util"] = { fileExists = exists, shell_escape = function(args)
        local out = {}
        for _, a in ipairs(args) do table.insert(out, "'" .. a:gsub("'", "'\\''") .. "'") end
        return table.concat(out, " ")
    end },
    ["ffi/posix_h"] = ffi.cdef("int getpid(void);") or true,
} do package.loaded[name] = module end
G_reader_settings = { readSetting = function() end }

local menu = { registerToMainMenu = function() end }

local function test(name, f)
    shown, ticks, scheduled, caches, engine = {}, {}, {}, {}, {}
    f()
    assert(count(work .. "/ram") == 0, name .. ": left something in memory")
    print("ok   " .. name)
end
local function load_plugin() return dofile(work .. "/plugin/main.lua") end
local Plugin = load_plugin()
local Loan = registry.known.liberations
local function loan(name) return work .. "/" .. name .. " 'loan'.loan" end

test("registers once, however often plugins are made", function()
    load_plugin()
    assert(registry.added == 1 and registry.ext == "loan")
    assert(#require("ui/elements/reader_menu_order").main == 2)
end)

test("a loan is read from memory and leaves nothing", function()
    local doc = Loan:new{ file = loan("current") }
    local folder = doc.loan.folder
    assert(doc:loadDocument() and doc:loadDocument())
    assert(engine.file == folder .. "/book.epub", "the engine gets the unlocked copy")
    assert(doc.file == loan("current"), "KOReader keeps the loan's own name")
    assert(not exists(engine.file), "the copy has no name once open")
    assert(engine.stream:read(2) == "PK", "but is still readable")
    assert(caches[1] == folder .. "/cache", "the cache is in memory")
    doc:close()
    assert(engine.cache_when_closed == folder .. "/cache", "still in memory while closing")
    assert(caches[#caches] == "on disk", "and back on disk for other books")
end)

test("looking up the title leaves the open book's cache alone", function()
    local doc = Loan:new{ file = loan("current") }
    assert(doc:loadDocument(false))
    doc:close()
    assert(#caches == 0)
end)

test("a shared document is locked by its last user", function()
    local doc = Loan:new{ file = loan("current") }
    doc.refs = 2
    doc:close()
    assert(doc.loan and exists(doc.loan.book))
    doc:close()
end)

test("an ended loan says so, once", function()
    local ok = pcall(Loan.new, Loan, { file = loan("ended") })
    assert(not ok)
    UIManager:show{ text = "No reader engine for this file or invalid file." }
    for _, f in ipairs(ticks) do f() end
    assert(#shown == 1 and shown[1].text == "This loan has ended.")
end)

test("a loan that ends while open is closed", function()
    local doc = Loan:new{ file = loan("short") }
    doc:loadDocument()
    local homes = 0
    local plugin = Plugin:new{ ui = { menu = menu, document = doc, onHome = function(ui)
        homes = homes + 1
        ui.document:close()
        ui.document = nil
    end } }
    plugin:onReaderReady()
    local wait = scheduled[plugin.check]
    assert(wait and wait > 0 and wait <= 8, "checks again when the loan is due")
    os.execute("sleep " .. wait)
    plugin.check()
    assert(homes == 1 and #shown == 1 and shown[1].text:match("^This loan has ended"))
    assert(not next(scheduled))
end)

test("other books are left alone", function()
    local plugin = Plugin:new{ ui = { menu = menu, document = { file = "/x.epub" } } }
    plugin:onReaderReady()
    plugin:onResume()
    assert(not next(scheduled) and #shown == 0)
end)

test("a missing program is explained", function()
    local Program = require("liberations_program")
    local path = Program.path
    Program.path = "/nowhere"
    local answer, problem = Program.ask("status", "x")
    Program.path = path
    assert(answer == nil and problem.error == "no-answer")
end)

test("a PIN goes to the program without a command line", function()
    local Program = require("liberations_program")
    local path = Program.path
    Program.path = work .. "/echo"
    local file = io.open(Program.path, "w")
    file:write('#!/bin/sh\nprintf \'{"args":"%s","heard":%s}\' "$*" "$(cat | wc -c)"\n')
    file:close()
    os.execute("chmod +x " .. Program.path)
    local answer = Program.tell({ number = "C1", pin = "1234" }, "signin", "test")
    Program.path = path
    assert(answer.args == "signin test" and answer.heard == #'{"number":"C1","pin":"1234"}')
end)
