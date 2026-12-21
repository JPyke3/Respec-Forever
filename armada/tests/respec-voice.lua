local function noop() end

local now, focus, active = 100, nil, nil
local keyDown, moving, placed = false, false, false
local primary, secondary = "F7", "CTRL-F8"
local reject, wire, buffered, bytes = nil, {}, {}, 0
local mic, badge, caption

local function widget()
    local scripts, hooks, events = {}, {}, {}
    local parts = {
        visible = true,
        SetSize = noop,
        SetPoint = noop,
        SetMovable = noop,
        SetClampedToScreen = noop,
        SetHighlightTexture = noop,
        RegisterForDrag = noop,
        SetScript = function(_, name, fn) scripts[name] = fn end,
        HookScript = function(_, name, fn)
            assert(not hooks[name], "a chat box hook was registered twice")
            hooks[name] = fn
        end,
        RegisterEvent = function(_, name) events[name] = true end,
        SetShown = function(self, value) self.visible = value end,
        IsVisible = function(self) return self.visible end,
        HasFocus = function(self) return focus == self end,
        CreateTexture = function()
            return { SetAllPoints = noop, SetAtlas = noop, SetSize = noop, SetPoint = noop, SetColorTexture = noop }
        end,
        CreateFontString = function()
            caption = {
                SetText = function(self, text) self.text = text end,
                SetPoint = noop,
                GetStringWidth = function(self) return #self.text * 7 end,
            }
            return caption
        end,
        StartMoving = function() moving = true end,
        StopMovingOrSizing = function() moving = false end,
        SetUserPlaced = function(_, value) placed = value end,
    }
    function parts:fire(name, ...)
        if scripts[name] then scripts[name](self, ...) end
        if hooks[name] then hooks[name](self, ...) end
    end
    function parts:event(name, ...)
        assert(events[name], name .. " was not registered")
        self:fire("OnEvent", name, ...)
    end
    return parts
end

UIParent = widget()
CreateFrame = function(kind)
    if kind == "Button" then
        mic = widget()
        return mic
    end
    badge = widget()
    return badge
end

local chat, elsewhere = widget(), widget()
local function activate(box) focus, active = box, box end
ChatFrameUtil = {
    GetActiveWindow = function() return active end,
    ChooseBoxForSend = function() return chat end,
    ActivateChat = activate,
}
GetCurrentKeyBoardFocus = function() return focus end
GetTime = function() return now end
GetBindingKey = function(command)
    assert(command == "RESPECVOICE_HOLD")
    return primary, secondary
end
IsKeyDown = function(key) return key == "F8" and keyDown end
SendChatMessage = function() error("voice sent chat") end
C_ChatInfo = { SendChatMessage = SendChatMessage }

local function log(line)
    local action = line:match("^RSV1|%d+|(%a+)$")
    if action then
        assert(action == "down" or action == "up" or action == "cancel", line)
        if action ~= "cancel" then assert(focus == chat, action .. " was written without chat focus") end
        if action == reject then return false end
    else
        assert(line:match("^RespecVoice pad x+$"), "unexpected log content")
    end
    buffered[#buffered + 1] = line
    bytes = bytes + #line + 29
    if bytes >= 49152 then
        for _, pending in ipairs(buffered) do
            if pending:find("^RSV1|") then wire[#wire + 1] = pending end
        end
        buffered, bytes = {}, 0
    end
end
C_Log = { LogMessage = log }

local dir = "armada/assets/RespecVoice/"
local tocFile = assert(io.open(dir .. "RespecVoice.toc"))
local toc = tocFile:read("*a")
tocFile:close()
assert(toc:find("## Interface: 16001\n", 1, true))
assert(toc:find("## X-Respec-Voice: 1\n", 1, true))
assert(not toc:find("Dependencies:", 1, true))
dofile(dir .. "Voice.lua")

local bindings = assert(io.open(dir .. "Bindings.xml"))
local xml = bindings:read("*a")
bindings:close()
local attributes, body = xml:match("<Binding%s+([^>]+)>(.-)</Binding>")
assert(attributes:find('runOnUp="true"', 1, true) and not attributes:find("default="))
local bind = assert(loadstring("return function(keystate) " .. body .. " end"))()

local function advance(seconds)
    now = now + seconds
    mic:fire("OnUpdate")
end

local function status(expected)
    local actual = badge.visible and caption.text or nil
    assert(actual == expected, string.format("expected status %s, got %s", tostring(expected), tostring(actual)))
end

local previous, id = 0, nil
local lineNumber = 0
local function expect(action, following)
    lineNumber = lineNumber + 1
    local line = wire[lineNumber] or ""
    local eventId, actual = line:match("^RSV1|(%d+)|(%a+)$")
    assert(actual == action, "expected " .. action .. ", got " .. line)
    if action == "down" then
        id = tonumber(eventId)
        assert(id > previous, "request IDs must increase")
        previous = id
    else
        assert(tonumber(eventId) == id, "follow-up event used a different request ID")
    end
    assert(#wire == lineNumber + (following or 0), "unexpected voice event count")
end

local function unchanged()
    assert(#wire == lineNumber, "unexpected voice event")
end

local function press()
    mic:fire("OnMouseDown", "LeftButton")
end

local function release()
    mic:event("GLOBAL_MOUSE_UP", "LeftButton")
    mic:fire("OnMouseUp", "LeftButton")
end

status(nil)
mic:fire("OnDragStart", "RightButton")
assert(moving)
mic:fire("OnDragStop", "RightButton")
assert(not moving and placed)
unchanged()

press()
assert(focus == chat, "the native draft must be focused before capture")
status("Listening")
expect("down")
release()
status("Processing")
expect("up")
assert(focus == chat)
chat.text = "private draft café"
for _ = 1, 5 do
    chat:fire("OnTextChanged", true)
    advance(0.08)
    status("Processing")
    unchanged()
end
advance(0.25)
status(nil)
assert(focus == chat and chat.text == "private draft café")
unchanged()

keyDown = true
bind("down")
expect("down")
bind("down")
release()
unchanged()
keyDown = false
advance(0.01)
expect("up")
bind("up")
unchanged()
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")
status(nil)
assert(focus == chat and chat.text == "private draft café")

press()
expect("down")
focus = elsewhere
chat:fire("OnEditFocusLost")
expect("cancel")
release()
press()
unchanged()
assert(focus == elsewhere, "voice must not steal another editor's focus")
release()

activate(chat)
press()
expect("down")
focus = nil
release()
expect("cancel")

press()
expect("down")
chat:fire("OnTextChanged", true)
expect("cancel")
release()
unchanged()

press()
expect("down")
release()
expect("up")
chat:fire("OnTextChanged", false)
expect("cancel")
assert(focus == chat)

press()
expect("down")
release()
expect("up")
press()
expect("cancel", 1)
expect("down")
release()
expect("up")
focus = elsewhere
chat:fire("OnEditFocusLost")
expect("cancel")
assert(focus == elsewhere)
activate(chat)

press()
expect("down")
advance(30)
expect("cancel")
status("Hold timed out")
release()
unchanged()

press()
expect("down")
release()
expect("up")
advance(75)
expect("cancel")
status("No voice result")
assert(focus == chat)

press()
expect("down")
release()
expect("up")
mic:event("PLAYER_LOGOUT")
expect("cancel")
mic:event("PLAYER_LEAVING_WORLD")
unchanged()

C_Log = nil
press()
status("Voice unavailable")
release()
unchanged()
C_Log = { LogMessage = log }

reject = "down"
press()
status("Voice unavailable")
release()
unchanged()
reject = "up"
press()
expect("down")
release()
expect("cancel")
status("Voice unavailable")
reject = nil

ChatEdit_GetActiveWindow = ChatFrameUtil.GetActiveWindow
ChatEdit_ChooseBoxForSend = ChatFrameUtil.ChooseBoxForSend
ChatEdit_ActivateChat = ChatFrameUtil.ActivateChat
ChatFrameUtil = nil
focus, active, now = nil, nil, 5000000
bind("down")
expect("down")
assert(focus == chat)
bind("up")
expect("up")
chat:fire("OnHide")
expect("cancel")

local device, connected, broken = 1, true, false
local buttons, probes = { false, false, false, false }, 0
local modifier, emulated
IsAltKeyDown = function() return modifier == "ALT" end
IsControlKeyDown = function() return modifier == "CTRL" end
IsShiftKeyDown = function() return modifier == "SHIFT" end
GetCVar = function(name) return emulated == name and "PAD3" or "none" end
C_GamePad = {
    GetActiveDeviceID = function() return device end,
    GetCombinedDeviceID = function() return 0 end,
    ButtonBindingToIndex = function(binding)
        assert(binding == "PAD3")
        return 3
    end,
    GetDeviceMappedState = function(id)
        assert(id == (device or 0), "wrong gamepad device sampled")
        probes = probes + 1
        if broken then error("unavailable mapped state") end
        if connected then return { buttons = buttons } end
    end,
}

local function west(down)
    buttons[4] = down
    advance(0.01)
end

primary, secondary = nil, nil
focus = nil
west(true)
focus = elsewhere
west(true)
unchanged()
assert(focus == elsewhere and probes == 0, "fallback must stay idle outside native chat")
activate(chat)
west(true)
unchanged()
west(false)
west(true)
expect("down")
status("Listening")
advance(0.01)
unchanged()
west(false)
expect("up")
status("Processing")
chat.text = "west draft café"
chat:fire("OnTextChanged", true)
advance(0.30)
status(nil)
assert(focus == chat and chat.text == "west draft café")
unchanged()

focus = nil
chat:fire("OnEditFocusLost")
buttons[4] = true
activate(chat)
advance(0.01)
unchanged()
west(false)
west(true)
expect("down")
focus = nil
chat:fire("OnEditFocusLost")
expect("cancel")
activate(chat)
west(true)
west(false)
unchanged()

for _, chord in ipairs({ "ALT", "CTRL", "SHIFT", "PAD" }) do
    modifier = chord
    buttons[1] = chord == "PAD"
    west(true)
    modifier, buttons[1] = nil, false
    west(true)
    west(false)
    unchanged()
end
emulated = "GamePadEmulateCtrl"
west(true)
emulated = nil
west(true)
west(false)
unchanged()

for slot = 1, 2 do
    if slot == 1 then primary = "F7" else secondary = "CTRL-F8" end
    west(true)
    primary, secondary = nil, nil
    west(true)
    west(false)
    unchanged()
end

primary = "F7"
mic:event("UPDATE_BINDINGS")
primary = nil
mic:event("UPDATE_BINDINGS")
west(true)
unchanged()
west(false)
device = 2
west(true)
unchanged()
west(false)
west(true)
expect("down")
connected = false
mic:event("GAME_PAD_DISCONNECTED")
expect("cancel")
west(false)
unchanged()
device, connected = nil, true
west(true)
unchanged()
west(false)
west(true)
expect("down")
broken = true
advance(0.01)
expect("cancel")
broken = false
west(true)
west(nil)
west(true)
unchanged()

west(false)
west(true)
expect("down")
press()
expect("cancel", 1)
expect("down")
west(false)
unchanged()
release()
expect("up")
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")

west(false)
west(true)
expect("down")
secondary, keyDown = "CTRL-F8", true
bind("down")
expect("cancel", 1)
expect("down")
west(false)
unchanged()
keyDown = false
advance(0.01)
expect("up")
bind("up")
unchanged()
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")
secondary = nil

west(false)
west(true)
expect("down")
advance(30)
expect("cancel")
status("Hold timed out")
west(true)
west(false)
unchanged()
reject = "down"
west(true)
status("Voice unavailable")
reject = nil
west(true)
west(false)
unchanged()
west(true)
expect("down")
mic:event("UPDATE_BINDINGS")
expect("cancel")
west(true)
west(false)
unchanged()

print("Respec Voice manual and west holds, focus and device safety, draft, and failures passed")
