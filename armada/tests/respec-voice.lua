local function noop() end

local now, focus, active = 100, nil, nil
local keyDown, moving, placed = false, false, false
local primary, secondary = "F7", "CTRL-F8"
local reject, wire, buffered, bytes = nil, {}, {}, 0
local mic, badge, caption, controller

local function widget(parent)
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
        UnregisterEvent = function(_, name) events[name] = nil end,
        SetShown = function(self, value)
            local wasVisible = self:IsVisible()
            self.visible = value
            if wasVisible and not self:IsVisible() then self:fire("OnHide") end
        end,
        IsVisible = function(self) return self.visible and (not parent or parent:IsVisible()) end,
        IsShown = function(self) return self.visible end,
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
CreateFrame = function(kind, _, parent)
    local frame = widget(parent)
    if kind == "Button" then
        mic = frame
    elseif parent == UIParent then
        controller = frame
    else
        badge = frame
    end
    return frame
end

local chat, elsewhere = widget(), widget()
function chat:GetText() return self.text end
function chat:GetAttribute(key) return self[key] end
local function openNativeChat() focus, active = chat, chat end
local wing, review
local voice = {
    shortcutLabel = function(preset) return "[" .. preset.label .. "]" end,
    reviewActions = function(yOffset)
        assert(yOffset == 8)
        return "A Send      B Back"
    end,
    showWing = function(preset)
        assert(not preset or not focus and preset.shoulder, "wing shown outside gameplay")
        wing = preset
    end,
    showReview = function(box)
        assert(not box or box == focus and box == chat and box:GetText() ~= "", "unsafe review prompt")
        review = box
    end,
}
local violations = 0
local function forbidden()
    violations = violations + 1
    error("voice changed focus, sent chat or took over a binding")
end
ChatFrameUtil = {
    GetActiveWindow = function() return active end,
    ChooseBoxForSend = function() return chat end,
    ActivateChat = forbidden,
}
local stickyEvent = "UI.QueryStickyFocusFrames"
local stickyCallback, stickyOwner
EventRegistry = {
    RegisterCallback = function(_, event, callback, owner)
        assert(event == stickyEvent)
        stickyCallback, stickyOwner = callback, owner
    end,
}
GetCurrentKeyBoardFocus = function() return focus end
GetTime = function() return now end
GetBindingKey = function(command)
    assert(command == "RESPECVOICE_HOLD")
    return primary, secondary
end
GetBindingText = function(key, prefix)
    assert(prefix == "KEY_")
    return key == "CTRL-F8" and "Ctrl-F8" or key
end
IsKeyDown = function(key) return key == "F8" and keyDown end
SetBinding, SetOverrideBinding, SetOverrideBindingClick = forbidden, forbidden, forbidden
SendChatMessage = forbidden
C_ChatInfo = { SendChatMessage = SendChatMessage }

local function log(line)
    local action = line:match("^RSV1|%d+|(%a+)$")
    if action then
        if action == "open" then
            assert(focus == nil, "asked to open chat over an editor")
        elseif action == "ready" then
            assert(focus == chat and active == chat and chat.text == "", "accepted an unsafe draft target")
        elseif action == "up" or action == "down" and focus then
            assert(focus == chat and active == chat, action .. " was written in another editor")
        else
            assert(action == "down" or action == "cancel", line)
        end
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

local options, registeredOptions
local checkboxes, settingsByVariable, rows
local nextFrame = {}
C_Timer = {
    After = function(delay, callback)
        assert(delay == 0)
        nextFrame[#nextFrame + 1] = callback
    end,
}
CreateSettingsListSectionHeaderInitializer = function(title) return title end
MinimalSliderWithSteppersMixin = { Label = { Right = "right" } }
Settings = {
    VarType = { Boolean = "boolean", Number = "number" },
    Default = { True = true },
    RegisterVerticalLayoutCategory = function(name)
        options = { name = name }
        checkboxes, settingsByVariable, rows = {}, {}, {}
        return options, { AddInitializer = function(_, header) rows[#rows + 1] = header end }
    end,
    RegisterAddOnSetting = function(category, id, field, db, kind, label, default)
        assert(category == options and not settingsByVariable[id])
        assert(type(default) == kind and db == RespecVoiceDB and field == "showMicrophoneButton")
        local setting = {
            label = label,
            default = default,
            GetValue = function() return db[field] end,
            SetValueChangedCallback = function(self, callback) self.callback = callback end,
            SetValue = function(self, value)
                assert(type(value) == kind)
                db[field] = value
                self.callback(self, value)
            end,
        }
        settingsByVariable[id] = setting
        return setting
    end,
    RegisterProxySetting = function(category, variable, kind, label, default, getter, setter)
        assert(category == options and not settingsByVariable[variable])
        assert(kind == "boolean" and type(default) == kind)
        local setting = {
            label = label,
            default = default,
            GetValue = getter,
            SetValue = function(self, value)
                assert(type(value) == kind)
                if value ~= self:GetValue() then
                    setter(value)
                    self.checked = value
                end
            end,
        }
        settingsByVariable[variable] = setting
        return setting
    end,
    NotifyUpdate = function(variable)
        local setting = assert(settingsByVariable[variable])
        setting.checked = setting:GetValue()
    end,
    CreateCheckbox = function(category, setting, tooltip)
        assert(category == options and not checkboxes[setting.label])
        setting.tooltip = tooltip
        setting.checked = setting:GetValue()
        function setting:click()
            self.checked = not self.checked
            self:SetValue(self.checked)
        end
        checkboxes[setting.label] = setting
        rows[#rows + 1] = setting
    end,
    CreateSliderOptions = function() error("Respec Voice registered slider options") end,
    CreateSlider = function() error("Respec Voice registered a slider") end,
    CreateDropdown = function() error("Respec Voice registered a dropdown") end,
    RegisterAddOnCategory = function(category) registeredOptions = category end,
}

local dir = "armada/assets/RespecVoice/"
local tocFile = assert(io.open(dir .. "RespecVoice.toc"))
local toc = tocFile:read("*a")
tocFile:close()
assert(toc:find("## Interface: 16001\n", 1, true))
assert(toc:find("## X-Respec-Voice: 1\n", 1, true))
assert(toc:find("## SavedVariables: RespecVoiceDB\n", 1, true))
assert(not toc:find("Dependencies:", 1, true))
assert(toc:find("Controller.lua\nVoice.lua", 1, true))
local loadVoice = assert(loadfile(dir .. "Voice.lua"))
loadVoice("RespecVoice", voice)
controller:event("ADDON_LOADED", "AnotherAddOn")
assert(RespecVoiceDB == nil and registeredOptions == nil, "settings must wait for Respec Voice's saved variables")
controller:event("ADDON_LOADED", "RespecVoice")
assert(registeredOptions and registeredOptions.name == "Respec Voice")
local showMicrophone = assert(checkboxes["Show microphone button"])
local shortcutLabels = { "LB + X", "LB + Y", "LB + B", "RB + X", "RB + Y", "RB + B", "X alone", "Off" }
local X_ALONE, OFF = 7, 8
local function shortcutRow(id)
    return assert(checkboxes["[" .. shortcutLabels[id] .. "]"])
end

local function checkShortcut(expected)
    for _, callback in ipairs(nextFrame) do callback() end
    nextFrame = {}
    assert(RespecVoiceDB.shortcut == expected)
    for id, label in ipairs(shortcutLabels) do
        local row, checked = shortcutRow(id), id == expected
        assert(row.checked == checked, "wrong visible check for " .. label)
        assert(row:GetValue() == checked, "wrong saved check for " .. label)
    end
end

local function selectShortcut(id)
    local row = shortcutRow(id)
    if not row.checked then row:click() end
    checkShortcut(id)
end

assert(#rows == 11 and rows[1] == showMicrophone and rows[2] == "Hold to talk  ·  Choose one")
assert(rows[11] == "Release to review      A Send      B Back")
checkShortcut(1)
for id in ipairs(shortcutLabels) do
    local row = shortcutRow(id)
    assert(rows[id + 2] == row and row.default == (id == 1))
    selectShortcut(id)
    row:click()
    checkShortcut(id)
end
showMicrophone:SetValue(false)
for _, row in ipairs(rows) do
    if type(row) == "table" then row:SetValue(row.default) end
end
checkShortcut(1)

local function presetHelp() return shortcutRow(1).tooltip() end
assert(presetHelp():find("Listening") and presetHelp():find("action"))
assert(presetHelp():find("F7 / Ctrl-F8", 1, true) and presetHelp():find("overrides the preset"))
primary = nil
controller:event("UPDATE_BINDINGS")
assert(presetHelp():find("Ctrl-F8", 1, true) and not presetHelp():find("F7", 1, true))
secondary = nil
controller:event("UPDATE_BINDINGS")
assert(not presetHelp():find("overrides the preset"))
primary, secondary = "F7", "CTRL-F8"
controller:event("UPDATE_BINDINGS")
checkShortcut(1)

local tooltipLines = {}
GameTooltip = {
    SetOwner = noop, SetText = noop, Show = noop,
    AddLine = function(_, line) tooltipLines[line] = true end,
}
mic:fire("OnEnter")
assert(tooltipLines["Selected preset · LB + X"] and tooltipLines[presetHelp()])
assert(showMicrophone:GetValue() == true and mic:IsVisible())

local bindings = assert(io.open(dir .. "Bindings.xml"))
local xml = bindings:read("*a")
bindings:close()
local attributes, body = xml:match("<Binding%s+([^>]+)>(.-)</Binding>")
assert(attributes:find('runOnUp="true"', 1, true) and not attributes:find("default="))
local bind = assert(loadstring("return function(keystate) " .. body .. " end"))()

local function advance(seconds)
    now = now + seconds
    if controller:IsVisible() then controller:fire("OnUpdate") end
end

local function status(expected)
    local actual = badge:IsVisible() and caption.text or nil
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
        assert(not review, "a new session left the previous review prompt visible")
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

local function mouseDown(frame)
    if not frame:IsVisible() then frame = elsewhere end
    if focus and focus ~= frame then
        local sticky
        if stickyCallback then
            stickyCallback(stickyOwner, {
                AddFrame = function(_, candidate)
                    sticky = sticky or (candidate == frame and candidate:IsVisible())
                end,
            })
        end
        if not sticky then
            local lost = focus
            focus = nil
            lost:fire("OnEditFocusLost")
        end
    end
    frame:fire("OnMouseDown", "LeftButton")
end

local function press()
    mouseDown(mic)
end

local function release()
    controller:event("GLOBAL_MOUSE_UP", "LeftButton")
    if mic:IsVisible() then mic:fire("OnMouseUp", "LeftButton") end
end

status(nil)
mic:fire("OnDragStart", "RightButton")
assert(moving)
mic:fire("OnDragStop", "RightButton")
assert(not moving and placed)
unchanged()

press()
assert(focus == nil and active == nil, "the mic opened chat instead of requiring native focus")
status("Open game chat, then hold to talk")
release()
unchanged()

bind("down")
assert(focus == nil and active == nil, "the binding opened chat instead of requiring native focus")
status("Open game chat, then hold to talk")
bind("up")
unchanged()

openNativeChat()
chat.text = "private draft café"
press()
assert(focus == chat, "the global mouse-down cleared chat focus before the mic hold")
status("Listening")
expect("down")
release()
status("Processing")
expect("up")
assert(focus == chat)
for _ = 1, 5 do
    chat:fire("OnTextChanged", true)
    advance(0.08)
    assert(not review)
    status("Processing")
    unchanged()
end
advance(0.25)
status(nil)
assert(focus == chat and chat.text == "private draft café" and review == chat)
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
mouseDown(elsewhere)
assert(focus == nil, "clicking outside the mic should still clear chat focus")
expect("cancel")
release()
focus = elsewhere
bind("down")
unchanged()
assert(focus == elsewhere, "voice must not steal another editor's focus")
bind("up")
press()
assert(focus == nil, "the mic must not keep another editor focused")
status("Open game chat, then hold to talk")
release()
unchanged()

openNativeChat()
press()
expect("down")
focus = nil
release()
expect("cancel")

openNativeChat()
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

local function routeDraft(prefix, kind, target, body)
    chat.text = ""
    press()
    expect("down")
    release()
    expect("up")
    chat.text = prefix .. body
    chat.chatType, chat.tellTarget = kind, target
    chat:fire("OnAttributeChanged", "chatType", kind)
    chat.text = body
    chat:fire("OnTextChanged", false)
    unchanged()
end

routeDraft("/party ", "PARTY", nil, "")
chat.text = "Wait for the healer."
chat:fire("OnTextChanged", true)
advance(0.3)
assert(review == chat and chat.text == "Wait for the healer.")
unchanged()
routeDraft("/whisper Ada ", "WHISPER", "Ada", "Hello")
advance(0.3)
assert(review == chat and chat.text == "Hello")
unchanged()
routeDraft("/2 ", "CHANNEL", nil, "")
chat:fire("OnTextChanged", false)
expect("cancel")
press()
expect("down")
release()
expect("up")
chat.text = "/party Wait"
chat:fire("OnAttributeChanged", "chatType", "PARTY")
chat.text = "Replaced by another add-on"
chat:fire("OnTextChanged", false)
expect("cancel")
chat.text = "private draft café"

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
openNativeChat()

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
controller:event("PLAYER_LOGOUT")
expect("cancel")
controller:event("PLAYER_LEAVING_WORLD")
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

local chatFrameUtil = ChatFrameUtil
ChatEdit_GetActiveWindow = ChatFrameUtil.GetActiveWindow
ChatEdit_ChooseBoxForSend = ChatFrameUtil.ChooseBoxForSend
ChatEdit_ActivateChat = ChatFrameUtil.ActivateChat
ChatFrameUtil = nil
focus, active, now = nil, nil, 5000000
bind("down")
assert(focus == nil and active == nil, "the legacy binding opened chat instead of requiring native focus")
status("Open game chat, then hold to talk")
bind("up")
unchanged()
openNativeChat()
bind("down")
expect("down")
assert(focus == chat)
bind("up")
expect("up")
chat:fire("OnHide")
expect("cancel")

local device, connected, broken = 1, true, false
local buttons, probes = {}, 0
for i = 1, 16 do buttons[i] = false end
local indices = { PAD1 = 4, PAD2 = 5, PAD3 = 6, PAD4 = 7, PADLSHOULDER = 12, PADRSHOULDER = 13 }
local modifier, emulated, ctrlButton = nil, nil, "PADLSHOULDER"
IsAltKeyDown = function() return modifier == "ALT" end
IsControlKeyDown = function() return modifier == "CTRL" or buttons[13] and ctrlButton == "PADLSHOULDER" end
IsShiftKeyDown = function() return modifier == "SHIFT" end
IsMetaKeyDown = function() return modifier == "META" end
GetCVar = function(name)
    if emulated == name then return "PAD3" end
    return name == "GamePadEmulateCtrl" and ctrlButton or "none"
end
C_GamePad = {
    GetActiveDeviceID = function() return device end,
    GetCombinedDeviceID = function() return 0 end,
    ButtonBindingToIndex = function(binding) return indices[binding] end,
    GetDeviceMappedState = function(id)
        assert(id == (device or 0), "wrong gamepad device sampled")
        probes = probes + 1
        if broken then error("unavailable mapped state") end
        if connected then return { buttons = buttons } end
    end,
}

local function west(down)
    buttons[7] = down
    advance(0.01)
end

primary, secondary = nil, nil
selectShortcut(X_ALONE)
focus = nil
west(true)
focus = elsewhere
west(true)
unchanged()
assert(focus == elsewhere and probes == 0, "fallback must stay idle before entering the world or in another editor")
openNativeChat()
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
buttons[7] = true
openNativeChat()
advance(0.01)
unchanged()
west(false)
west(true)
expect("down")
focus = nil
chat:fire("OnEditFocusLost")
expect("cancel")
openNativeChat()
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
controller:event("UPDATE_BINDINGS")
primary = nil
controller:event("UPDATE_BINDINGS")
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
controller:event("GAME_PAD_DISCONNECTED")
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
controller:event("UPDATE_BINDINGS")
expect("cancel")
west(true)
west(false)
unchanged()

press()
expect("down")
showMicrophone:SetValue(false)
assert(not mic:IsVisible() and focus == chat)
status("Listening")
release()
expect("up")
status("Processing")
press()
assert(focus == nil, "the hidden microphone intercepted a click")
expect("cancel")

openNativeChat()
west(false)
west(true)
expect("down")
status("Listening")
selectShortcut(OFF)
expect("cancel")
assert(focus == chat)
west(false)
west(true)
unchanged()

primary = "F7"
bind("down")
expect("down")
status("Listening")
bind("up")
expect("up")
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")
primary = nil

showMicrophone:SetValue(true)
press()
expect("down")
release()
expect("up")
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")
selectShortcut(X_ALONE)
west(true)
unchanged()
west(false)
west(true)
expect("down")
west(false)
expect("up")
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")

ChatFrameUtil = chatFrameUtil
chat, device = widget(), 1
local slashBinding = "OPENCHATSLASH"
GetBindingAction = function(key, overrides)
    assert(key == "/" and overrides == true, "must check the effective slash binding")
    return slashBinding
end
local panel, holder, scans = nil, nil, 0
GetUIPanel = function(slot)
    scans = scans + 1
    if slot == "center" then return panel end
end
local function captureState() return { holder = holder } end
WowCompanion = { capture = { state = captureState } }
GamepadMode = { FrameControlsManager = { shownFrames = {} } }
GameMenuFrame, WorldFrame = widget(), widget()
GameMenuFrame.visible = false
local clears = 0
function chat:GetText() return self.text end
function chat:GetCursorPosition() return self.cursor end
function chat:SetText(value)
    clears = clears + 1
    assert(self == focus and active == self and self.text == "/" and self.cursor == 1 and value == "")
    self.text, self.cursor = value, 0
    self:fire("OnTextChanged", false)
end
local function gameplay()
    focus, active = nil, nil
    west(false)
end
local function record()
    gameplay()
    west(true)
    advance(0.45)
    expect("down")
    status("Listening")
    assert(focus == nil)
end
local function requestChat()
    record()
    west(false)
    expect("open")
    assert(focus == nil and active == nil)
end
local function nativeText(text, cursor)
    openNativeChat()
    chat.text, chat.cursor = text, cursor or #text
    chat:fire("OnTextChanged", false)
end

gameplay()
west(true)
controller:event("PLAYER_ENTERING_WORLD")
advance(1)
advance(1)
west(false)
unchanged()
assert(scans == 0, "idle frames scanned UI panels")
local LB, RB, X = "PADLSHOULDER", "PADRSHOULDER", "PAD3"
do
    local changed = 0
    WowCompanion.voiceBindingChanged = function() changed = changed + 1 end
    local function expectShortcut(face, shoulder)
        local binding = RespecVoice_GetTalkShortcut()
        if face then
            assert(binding and binding.face == face and binding.shoulder == shoulder)
        else
            assert(not binding, "an unavailable shortcut was published")
        end
    end
    for id, expected in ipairs({ {X, LB}, {"PAD4", LB}, {"PAD2", LB}, {X, RB},
        {"PAD4", RB}, {"PAD2", RB}, {X}, {} }) do
        local before = changed
        selectShortcut(id)
        assert(changed == before + 1, "changing the preset must request an updated HUD")
        expectShortcut(expected[1], expected[2])
    end
    primary = X
    controller:event("UPDATE_BINDINGS")
    assert(changed == 9)
    expectShortcut(X)
    primary = "CTRL-PAD2"
    expectShortcut("PAD2", LB)
    ctrlButton = RB
    controller:event("CVAR_UPDATE", "GamePadEmulateCtrl")
    assert(changed == 10)
    expectShortcut("PAD2", RB)
    ctrlButton = "PADLTRIGGER"
    expectShortcut()
    ctrlButton = LB
    primary, secondary = nil, "CTRL-PAD4"
    expectShortcut("PAD4", LB)
    selectShortcut(1)
    primary, secondary = "F7", nil
    expectShortcut()
    primary = "CTRL-SHIFT-PAD2"
    expectShortcut()
    primary = "PAD2"
    expectShortcut()
    primary = nil
    expectShortcut(X, LB)
    local copy = RespecVoice_GetTalkShortcut()
    copy.face = "PAD4"
    expectShortcut(X, LB)
    local before = changed
    controller:event("GAME_PAD_CONFIGS_CHANGED")
    assert(changed == before + 1)
    selectShortcut(X_ALONE)
    before = changed
    controller:event("PLAYER_LEAVING_WORLD")
    assert(changed == before + 1)
    expectShortcut()
    controller:event("PLAYER_ENTERING_WORLD")
    expectShortcut(X)
    WowCompanion.voiceBindingChanged = nil
end
local function pad(...)
    for i = 1, 16 do buttons[i] = false end
    for _, key in ipairs({...}) do buttons[indices[key] + 1] = true end
    advance(0.01)
end
local function checkWing(shoulder, face)
    if shoulder then
        assert(wing and wing.shoulder == shoulder and wing.face == face)
        assert(wing.label == shortcutLabels[RespecVoiceDB.shortcut])
    else
        assert(not wing, "stale gameplay wing")
    end
end

for index, shoulder in ipairs({ LB, RB }) do
    for slot, face in ipairs({ X, "PAD4", "PAD2" }) do
        selectShortcut((index - 1) * 3 + slot)
        gameplay()
        checkWing()
        pad(shoulder)
        checkWing(shoulder, face)
        advance(1)
        pad(shoulder, face)
        advance(0.449)
        unchanged()
        checkWing(shoulder, face)
        pad(shoulder)
        unchanged()
        pad(shoulder, face)
        advance(0.45)
        expect("down")
        checkWing(shoulder, face)
        pad(shoulder)
        advance(0.5)
        checkWing(shoulder, face)
        unchanged()
        pad()
        checkWing()
        advance(0.1)
        expect("open")
        nativeText("/")
        advance(0.01)
        expect("ready")
        chat:fire("OnKeyDown", "BACKSPACE")
        expect("cancel")

        gameplay()
        pad(shoulder, face)
        advance(0.45)
        expect("down")
        pad(face)
        advance(0.5)
        checkWing()
        unchanged()
        pad()
        expect("open")
        controller:event("UPDATE_BINDINGS")
        expect("cancel")
    end
end
clears = 0
selectShortcut(1)
gameplay()
pad(X)
pad(LB, X)
advance(1)
checkWing()
pad()
unchanged()
for _, block in ipairs({
    function(on) modifier = on and "SHIFT" or nil end,
    function(on) buttons[5] = on end,
    function(on) secondary = on and "F7" or nil end,
    function(on) panel = on and elsewhere or nil end,
    function(on) focus = on and elsewhere or nil end,
    function(on) indices.PADLSHOULDER = on and 11 or 12 end,
    function(on) selectShortcut(on and 2 or 1) end,
}) do
    pad(LB, X)
    advance(0.45)
    expect("down")
    block(true)
    advance(0.01)
    checkWing()
    expect("cancel")
    block(false)
    advance(1)
    pad()
    unchanged()
end
ctrlButton, modifier = "none", "CTRL"
pad(LB, X)
advance(1)
checkWing()
ctrlButton, modifier = LB, nil
pad()
unchanged()
pad(LB, X)
advance(0.45)
expect("down")
shortcutRow(1):click()
checkShortcut(1)
unchanged()
pad(LB)
pad(LB, X)
expect("cancel")
checkWing()
pad()
unchanged()
pad(LB, X)
advance(0.45)
expect("down")
pad(X)
advance(30)
expect("cancel")
pad()
unchanged()
openNativeChat()
pad()
pad(LB)
checkWing()
pad(LB, X)
expect("down")
pad(LB)
unchanged()
pad()
expect("up")
pad(LB, X)
expect("cancel", 1)
expect("down")
advance(0.01)
unchanged()
pad()
expect("up")
chat.text = ""
chat:fire("OnTextChanged", true)
advance(0.25)
assert(not review, "empty chat prompted to send")
selectShortcut(X_ALONE)
gameplay()
west(true)
west(false)
unchanged()
west(true)
advance(0.44)
west(false)
unchanged()
for _, block in ipairs({
    function(on) secondary = on and "F7" or nil end,
    function(on) buttons[2] = on end,
    function(on) modifier = on and "SHIFT" or nil end,
    function(on) modifier = on and "META" or nil end,
    function(on) GameMenuFrame.visible = on end,
    function(on) panel = on and elsewhere or nil end,
    function(on) GamepadMode.FrameControlsManager.shownFrames = on and { elsewhere } or {} end,
    function(on) holder = on and "pad:chat" or nil end,
    function(on) WorldFrame.visible = not on end,
    function(on) focus = on and elsewhere or nil end,
    function(on) device = on and 2 or 1 end,
    function(on) selectShortcut(on and OFF or X_ALONE) end,
}) do
    west(true)
    block(true)
    advance(0.2)
    block(false)
    advance(1)
    west(false)
    unchanged()

    record()
    block(true)
    west(false)
    expect("cancel")
    block(false)
    west(false)
    unchanged()

    requestChat()
    block(true)
    advance(0.01)
    expect("cancel")
    block(false)
    west(false)
    unchanged()
end
west(true)
openNativeChat()
advance(1)
unchanged()
record()
openNativeChat()
advance(0.01)
expect("cancel")
west(false)
unchanged()
record()
controller:event("GAME_PAD_DISCONNECTED")
expect("cancel")
west(false)
unchanged()
record()
advance(30)
expect("cancel")
status("Hold timed out")
west(false)
unchanged()
record()
slashBinding = "ACTIONBUTTON1"
west(false)
expect("cancel")
status("Open chat and hold again")
slashBinding = "OPENCHATSLASH"
record()
reject = "open"
west(false)
expect("cancel")
status("Voice unavailable")
reject = nil
requestChat()
controller:event("UPDATE_BINDINGS")
expect("cancel")
requestChat()
controller:SetShown(false)
expect("cancel")
controller:SetShown(true)
requestChat()
controller:event("PLAYER_LEAVING_WORLD")
expect("cancel")
gameplay()
west(true)
advance(1)
unchanged()
controller:event("PLAYER_ENTERING_WORLD")
requestChat()
focus = elsewhere
advance(0.01)
expect("cancel")
assert(focus == elsewhere)
requestChat()
local unwatchable = widget()
unwatchable.HookScript = function() error("hooks unavailable") end
unwatchable.GetText = function() return "/" end
unwatchable.GetCursorPosition = function() return 1 end
unwatchable.SetText = forbidden
focus, active = unwatchable, unwatchable
advance(0.01)
expect("cancel")
requestChat()
nativeText("/")
active = elsewhere
advance(0.01)
expect("cancel")
requestChat()
nativeText("draft")
advance(0.01)
expect("cancel")
assert(chat.text == "draft")
requestChat()
nativeText("/", 0)
advance(0.01)
expect("cancel")
requestChat()
nativeText("/")
advance(2)
expect("cancel")
status("Open chat and hold again")
assert(chat.text == "/" and clears == 0, "an expired request cleared chat")
local clearSlash = chat.SetText
for _, failClear in ipairs({
    noop,
    function(self) self.text, focus = "", elsewhere end,
    function(self)
        self.text = ""
        self:fire("OnHide")
    end,
}) do
    requestChat()
    chat.SetText = failClear
    nativeText("/")
    advance(0.01)
    expect("cancel")
end
chat.SetText = clearSlash
chat.chatFrame = widget()
requestChat()
nativeText("/")
GamepadMode.FrameControlsManager.shownFrames = {chat.chatFrame, elsewhere}
advance(0.01)
expect("cancel")
assert(chat.text == "/")
GamepadMode.FrameControlsManager.shownFrames = {}
requestChat()
nativeText("")
advance(0.01)
unchanged()
focus = nil
chat:fire("OnEditFocusLost")
expect("cancel")
requestChat()
advance(0.5)
nativeText("")
GamepadMode.FrameControlsManager.shownFrames = {chat.chatFrame}
advance(0.5)
unchanged()
nativeText("/")
advance(0.1)
expect("ready")
GamepadMode.FrameControlsManager.shownFrames = {}
status("Processing")
assert(clears == 1 and chat.text == "" and focus == chat)
chat.text = "unsent draft"
chat:fire("OnTextChanged", true)
advance(0.24)
assert(not review)
advance(0.25)
status(nil)
assert(focus == chat and chat.text == "unsent draft" and review == chat)
focus = nil
chat:fire("OnEditFocusLost")
assert(not review)
unchanged()
requestChat()
nativeText("/")
advance(0.01)
expect("ready")
chat:fire("OnKeyDown", "BACKSPACE")
expect("cancel")
assert(clears == 2)
requestChat()
nativeText("/")
reject = "ready"
advance(0.01)
expect("cancel")
status("Voice unavailable")
reject = nil

function chat:SetText(value)
    assert(self.text == "/" and value == "")
    self.text, self.cursor = value, 0
end
requestChat()
nativeText("/")
advance(0.01)
advance(0.03)
unchanged()
chat:fire("OnTextChanged", false)
advance(0.01)
expect("ready")
chat:fire("OnTextChanged", false)
expect("cancel")
requestChat()
nativeText("/")
advance(0.01)
unchanged()
chat.text = "my own draft"
chat:fire("OnTextChanged", true)
expect("cancel")
assert(chat.text == "my own draft")
requestChat()
nativeText("/")
advance(0.01)
advance(2)
expect("cancel")
chat.SetText = clearSlash

selectShortcut(1)
gameplay()
pad(LB)
checkWing(LB, X)
primary = "F7"
controller:event("UPDATE_BINDINGS")
checkWing()
pad(LB, X)
advance(1)
checkWing()
pad()
unchanged()

for _, block in ipairs({
    function(on) focus = on and elsewhere or nil end,
    function(on) holder = on and "pad:chat" or nil end,
    function(on) panel = on and elsewhere or nil end,
    function(on) WorldFrame.visible = not on end,
    function(on) WowCompanion.capture.state = on and error or captureState end,
}) do
    block(true)
    bind("down")
    bind("up")
    unchanged()
    block(false)
    bind("down")
    expect("down")
    block(true)
    advance(0.01)
    expect("cancel")
    block(false)
    bind("up")
    unchanged()
    bind("down")
    expect("down")
    block(true)
    bind("up")
    expect("cancel")
    block(false)
    bind("down")
    expect("down")
    bind("up")
    expect("open")
    block(true)
    advance(0.01)
    expect("cancel")
    block(false)
end
bind("down")
expect("down")
controller:event("UPDATE_BINDINGS")
expect("cancel")
bind("down")
expect("down")
advance(30)
expect("cancel")
status("Hold timed out")
bind("down")
expect("down")
bind("down")
bind("up")
bind("up")
expect("open")
nativeText("/")
advance(0.01)
expect("ready")
chat.text = "custom binding draft"
chat:fire("OnTextChanged", true)
advance(0.25)
advance(1)
assert(review == chat and chat.text == "custom binding draft")
controller:event("GAME_PAD_CONFIGS_CHANGED")
assert(not review)
unchanged()

showMicrophone:SetValue(false)
selectShortcut(OFF)
primary, secondary, keyDown = nil, "CTRL-F8", true
gameplay()
modifier = "CTRL"
bind("down")
expect("down")
modifier = nil
bind("up")
advance(0.01)
unchanged()
keyDown = false
advance(0.01)
expect("open")
controller:event("UPDATE_BINDINGS")
expect("cancel")
keyDown = true
modifier = "CTRL"
bind("down")
expect("down")
keyDown = false
advance(0.01)
unchanged()
modifier = nil
advance(0.01)
expect("open")
bind("up")
nativeText("/")
advance(0.01)
expect("ready")
chat.text = "keyboard draft"
chat:fire("OnTextChanged", true)
advance(0.25)
assert(review == chat)
controller:event("PLAYER_LEAVING_WORLD")
assert(not review)
unchanged()
secondary = nil

local savedPreferences = RespecVoiceDB
local function reload(db, expected)
    RespecVoiceDB = nil
    loadVoice("RespecVoice", voice)
    RespecVoiceDB = db
    controller:event("ADDON_LOADED", "RespecVoice")
    assert(RespecVoiceDB.shortcut == expected and RespecVoiceDB.holdLeftFaceButton == nil)
    if Settings then checkShortcut(expected) end
end
reload({holdLeftFaceButton = false, showMicrophoneButton = false}, OFF)
assert(not mic:IsVisible())
reload({holdLeftFaceButton = true}, 1)
assert(mic:IsVisible())
reload({shortcut = "bogus"}, 1)
reload({shortcut = 99}, 1)
reload({shortcut = 5, holdLeftFaceButton = false}, 5)
controller:event("PLAYER_ENTERING_WORLD")
gameplay()
pad(RB)
checkWing(RB, "PAD4")
controller:event("PLAYER_LEAVING_WORLD")
checkWing()
pad()
Settings = nil
reload(savedPreferences, OFF)
assert(not mic:IsVisible(), "the saved microphone preference was lost")
controller:event("PLAYER_ENTERING_WORLD")
assert(not RespecVoice_GetTalkShortcut(), "reloading with Voice off must clear the reported shortcut")
gameplay()
pad(LB, X)
advance(1)
checkWing()
pad()
unchanged()
chat = widget()
openNativeChat()
west(false)
west(true)
unchanged()
secondary, keyDown = "CTRL-F8", true
bind("down")
expect("down")
status("Listening")
keyDown = false
advance(0.01)
expect("up")
status("Processing")

assert(violations == 0)
print("Respec Voice shortcuts, wing and review prompts, bindings, draft safety, and saved options passed")
