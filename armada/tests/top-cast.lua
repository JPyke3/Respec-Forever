-- Exercise Hub's actual layout store and cast bar commands without a game client.
local function noop() end
local now, combat, character, applied = 10, false, "One-Realm", 0
GetTime = function() return now end
InCombatLockdown = function() return combat end
C_Timer = { After = noop, NewTicker = noop }
SlashCmdList = {}
CreateFrame = function()
    return setmetatable({CreateTexture = function() return CreateFrame() end}, {
        __index = function(_, key) if key ~= "tex" then return noop end end,
    })
end
local stickyCallback, stickyOwner
EventRegistry = {
    RegisterCallback = function(_, event, callback, owner)
        assert(event == "UI.QueryStickyFocusFrames" and not stickyCallback)
        stickyCallback, stickyOwner = callback, owner
    end,
}
local root = "armada/assets/addons/"
dofile(root .. "WowCompanion/Safety.lua")
local wc = WowCompanion
wc.emit = noop
wc.charKey = function() return character end
wc.encode, wc.send, wc.push = function(d) return d end, noop, noop
dofile(root .. "WowCompanion/TapPad.lua")
dofile(root .. "WowCompanionHub/Hub.lua")
local lay = wc.layEditor
lay.pieces.cbar = {
    base=function() return 960, 850 end, size=function() return 200, 40 end,
    off=function() return -100,-20 end, apply=function() applied=applied+1 end,
    want=function() return true end, on=function() return false end, sn=100, sx=100,
}
lay.order, lay.ready = {"cbar"}, true
local function move(...)
    for _,col in ipairs({...}) do wc.hub.castLayoutTap(col); now=now+0.15 end
end
move(41,46,55,46,53,44)
assert(not wc.lay.saved("cbar"))
move(53)
local e = assert(wc.lay.saved("cbar"))
assert(e.dx==0 and e.dy==-580 and e.s==100 and applied==1)
character="Two-Realm"
assert(not wc.lay.saved("cbar"))
move(41,42,51,42,51,42,51)
e=assert(wc.lay.saved("cbar"))
assert(e.dx==-860 and e.dy==-830)
combat=true
move(40)
assert(wc.lay.saved("cbar"))
combat=false
move(40)
assert(not wc.lay.saved("cbar"))
character="One-Realm"
assert(wc.lay.saved("cbar").dy==-580 and applied==3)
print("top cast position, bounds, combat, character isolation and reset passed")

local function size() return 960, 540 end
GetPhysicalScreenSize = size
UIParent = { GetWidth = size, GetHeight = function() return 540 end }
wc.pad.op("pause", "pause", noop, {cols = 60})
wc.pad.op("pnav", "pnav", noop)
assert(wc.pad.layout())
local pause, pnav = wc.pad.rows.pause.cells, wc.pad.rows.pnav.cells
local visible, focused = true, true
local chat = { IsVisible = function() return visible end, HasFocus = function() return focused end }
local focus, active = chat, chat
GetCurrentKeyBoardFocus = function() return focus end
ChatFrameUtil = { GetActiveWindow = function() return active end }

local function sticky(mouse, underneath)
    GetMouseFoci = function() return {mouse, underneath} end
    local added = {}
    if stickyCallback then
        stickyCallback(stickyOwner, { AddFrame = function(_, frame) added[#added + 1] = frame end })
    end
    return unpack(added)
end

assert(sticky(pause[40]) == pause[40], "controller renewal drops native chat focus")
for _, col in ipairs({38, 12, 30, 13, 0, 1, 8, 7, 27, 37}) do
    assert(sticky(pnav[col]) == pnav[col], "Polestar sync drops native chat focus at column " .. col)
end
local world = {}
assert(not sticky(world, pause[40]), "ordinary click-away must dismiss chat")
assert(not sticky(pause[41]), "controller release must dismiss chat")
assert(not sticky(pnav[16]), "Polestar Back must dismiss chat")
assert(not sticky(pnav[39]), "Polestar cancel must dismiss chat")
focus = {}
assert(not sticky(pause[40]), "unrelated editors must keep their normal focus behavior")
focus, active = chat, nil
assert(not sticky(pause[40]), "the chat editor must be active")
active, visible = chat, false
assert(not sticky(pause[40]), "hidden chat must keep its normal focus behavior")
visible, focused = true, false
assert(not sticky(pause[40]), "chat must have focus")
focused = true
ChatFrameUtil = nil
ChatEdit_GetActiveWindow = function() return active end
assert(sticky(pause[40]) == pause[40], "legacy native chat editor loses focus")
GetCurrentKeyBoardFocus = nil
assert(not sticky(pause[40]), "focus API is optional")
print("TapPad background clicks preserve native chat focus and allow ordinary click-away")
