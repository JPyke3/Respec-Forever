local addonName, voice = ...

BINDING_HEADER_RESPECVOICE = "Respec Voice"
BINDING_NAME_RESPECVOICE_HOLD = "Hold to Talk"

local HOLD_SECONDS = 30
local PROCESS_SECONDS = 75
local CHAR_QUIET_SECONDS = 0.25
local GAMEPLAY_HOLD_SECONDS = 0.45
local OPEN_SECONDS = 2
local OPEN_HINT = "Open chat and hold again"
local SHORTCUT_HELP = "Hold the bumper first for a combo. Speak when Listening appears. "
    .. "Release to review. WoW may also trigger the button's usual action."
local DEFAULT, OFF = 1, 8
local shortcutsById = {
    [DEFAULT] = { shoulder = "PADLSHOULDER", face = "PAD3", label = "LB + X" },
    [2] = { shoulder = "PADLSHOULDER", face = "PAD4", label = "LB + Y" },
    [3] = { shoulder = "PADLSHOULDER", face = "PAD2", label = "LB + B" },
    [4] = { shoulder = "PADRSHOULDER", face = "PAD3", label = "RB + X" },
    [5] = { shoulder = "PADRSHOULDER", face = "PAD4", label = "RB + Y" },
    [6] = { shoulder = "PADRSHOULDER", face = "PAD2", label = "RB + B" },
    [7] = { face = "PAD3", label = "X alone" },
    [OFF] = { label = "Off" },
}
local PAD = "RespecVoice pad " .. string.rep("x", 500)
local PAD_LINES = math.ceil(61440 / (500 + 29))

local controller = CreateFrame("Frame", nil, UIParent)
local button = CreateFrame("Button", "RespecVoiceMicButton", UIParent)
button:SetSize(36, 36)
button:SetPoint("BOTTOMLEFT", UIParent, "BOTTOMLEFT", 22, 230)
button:SetMovable(true)
button:SetClampedToScreen(true)
button:RegisterForDrag("RightButton")

local face = button:CreateTexture(nil, "BACKGROUND")
face:SetAllPoints()
local icon = button:CreateTexture(nil, "ARTWORK")
icon:SetAtlas("voicechat-icon-mic")
icon:SetSize(24, 24)
icon:SetPoint("CENTER")
button:SetHighlightTexture("Interface\\Buttons\\UI-Common-MouseHilight")

local badge = CreateFrame("Frame", nil, controller)
badge:SetPoint("BOTTOM", button, "TOP", 0, 5)
badge:SetClampedToScreen(true)
local backdrop = badge:CreateTexture(nil, "BACKGROUND")
backdrop:SetAllPoints()
backdrop:SetColorTexture(0.07, 0.06, 0.09, 0.96)
local caption = badge:CreateFontString(nil, "ARTWORK", "GameFontNormal")
caption:SetPoint("CENTER")

local session, noticeUntil, armed
local preferences, inWorld

local emulatedModifiers = { CTRL = "GamePadEmulateCtrl", SHIFT = "GamePadEmulateShift", ALT = "GamePadEmulateAlt" }

function RespecVoice_GetTalkShortcut()
    if not preferences or not inWorld then return end
    local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
    local binding = primary or secondary
    if binding then
        if binding == "PAD3" then return { face = binding } end
        local modifier, face = binding:match("^([A-Z]+)%-(PAD[234])$")
        local cvar = emulatedModifiers[modifier]
        if not cvar then return end
        local shoulder = GetCVar(cvar)
        if shoulder == "PADLSHOULDER" or shoulder == "PADRSHOULDER" then
            return { face = face, shoulder = shoulder }
        end
        return
    end
    local preset = shortcutsById[preferences.shortcut]
    if preset.face then return { face = preset.face, shoulder = preset.shoulder } end
end

local function publishShortcutChange()
    local changed = WowCompanion and WowCompanion.voiceBindingChanged
    if type(changed) == "function" then pcall(changed) end
end
local lastId = 0
local watched = setmetatable({}, { __mode = "k" })

local function show(message, r, g, b, seconds)
    face:SetColorTexture(r or 0.13, g or 0.12, b or 0.16, 0.95)
    caption:SetText(message or "")
    badge:SetSize(caption:GetStringWidth() + 20, 26)
    badge:SetShown(message ~= nil)
    noticeUntil = seconds and GetTime() + seconds or nil
end

local function emit(id, action)
    local log = C_Log and C_Log.LogMessage
    if type(log) ~= "function" then return false end

    local ok, result = pcall(log, string.format("RSV1|%.0f|%s", id, action))
    if not ok or result == false then return false end

    -- General.log is block buffered. Use the companion sink's 60 KiB pad budget.
    for _ = 1, PAD_LINES do
        ok, result = pcall(log, PAD)
        if not ok or result == false then return false, true end
    end
    return true
end

local function listening()
    return session and session.phase == "listening"
end

local function cancel(message)
    if not session then return end
    if session.shortcut then voice.showWing(nil) end
    local id = session.id
    session = nil
    if not emit(id, "cancel") then message = "Voice unavailable" end
    if message then
        show(message, 0.37, 0.15, 0.18, 2)
    else
        show()
    end
end

local function resetShortcut()
    armed = nil
    voice.showWing(nil)
    voice.showReview(nil)
    if session and session.shortcut and session.phase ~= "processing" then cancel() end
end

local function focused(box)
    return box:IsVisible() and box:HasFocus() and GetCurrentKeyBoardFocus() == box
end

local function focusedChat()
    local focus = GetCurrentKeyBoardFocus()
    if not focus then return end
    local active = ChatFrameUtil and ChatFrameUtil.GetActiveWindow or ChatEdit_GetActiveWindow
    if active and active() == focus and focused(focus) then return focus end
end

local function cancelForBox(box)
    if session and session.box == box then cancel() end
end

local function leaveBox(box)
    if armed and armed.box == box then armed = nil end
    voice.showReview(nil)
    cancelForBox(box)
end

-- WoW sets chatType before replacing a typed channel prefix with its message.
local function channelSelected(box, name, kind)
    if name ~= "chatType" or not session or session.phase ~= "processing" or session.box ~= box then return end
    session.route = nil
    local command, message = box:GetText():match("^(/%S+)%s+(.*)$")
    if not command or not kind or focusedChat() ~= box then return end
    if kind == "WHISPER" or kind == "BN_WHISPER" then
        local target = box:GetAttribute("tellTarget")
        if type(target) == "string" and message:sub(1, #target + 1):lower() == target:lower() .. " " then
            message = message:sub(#target + 2)
        end
    end
    session.route = { kind = kind, message = message }
end

local function textChanged(box, userInput)
    if not session or session.box ~= box then return end
    if session.phase == "opening" then
        local text = box:GetText()
        if session.slash == "clearing" and not userInput and text == "" then
            session.slash = "cleared"
        elseif session.slash or (text ~= "" and text ~= "/") then
            cancel(OPEN_HINT)
        end
        return
    end
    if session.phase == "listening" then return cancel() end
    if not userInput then
        local route = session.route
        if not route or focusedChat() ~= box or box:GetAttribute("chatType") ~= route.kind
            or box:GetText() ~= route.message then return cancel() end
        session.route = nil
    end
    -- Printable WM_CHAR arrives without OnKeyDown. Let the full batch reach chat.
    session.quietUntil = GetTime() + CHAR_QUIET_SECONDS
end

local function watch(box)
    if watched[box] == nil then
        watched[box] = pcall(function()
            box:HookScript("OnEditFocusLost", leaveBox)
            box:HookScript("OnHide", leaveBox)
            box:HookScript("OnMouseDown", cancelForBox)
            box:HookScript("OnKeyDown", cancelForBox)
            box:HookScript("OnAttributeChanged", channelSelected)
            box:HookScript("OnTextChanged", textChanged)
        end)
    end
    return watched[box]
end

local windows = {
    "LootFrame", "GossipFrame", "QuestFrame", "MerchantFrame", "TaxiFrame", "BankFrame", "MailFrame", "TradeFrame",
    "ClassTrainerFrame", "GameMenuFrame", "StaticPopup1", "StaticPopup2", "StaticPopup3", "StaticPopup4",
    "ReadyCheckFrame", "GroupLootFrame1", "GamepadRadial",
}
local panelSlots = { "left", "center", "right", "doublewide", "fullscreen" }
local function competingUI(chatFrame)
    local capture = WowCompanion and WowCompanion.capture
    if capture and capture.state and capture.state().holder then return true end
    local manager = GamepadMode and GamepadMode.FrameControlsManager
    if manager and manager.shownFrames then
        for _, frame in ipairs(manager.shownFrames) do
            if frame ~= chatFrame and frame:IsShown() then return true end
        end
    end
    for _, slot in ipairs(panelSlots) do
        local panel = GetUIPanel and GetUIPanel(slot)
        if panel and panel:IsShown() then return true end
    end
    for _, name in ipairs(windows) do
        local frame = _G[name]
        if frame and frame:IsShown() then return true end
    end
end

local function gameplayAvailable(box)
    if not inWorld or (WorldFrame and not WorldFrame:IsVisible()) then return false end
    if GetCurrentKeyBoardFocus() ~= box then return false end
    local ok, blocked = pcall(competingUI, box and box.chatFrame)
    return ok and not blocked
end

local function begin(control, key, shortcut)
    if not controller:IsVisible() then return end
    if listening() and not session.shortcut then return end
    armed = nil
    if not shortcut then voice.showWing(nil) end
    voice.showReview(nil)
    cancel()

    local ok, box = true, shortcut and shortcut.box
    if not shortcut then ok, box = pcall(focusedChat) end
    if not ok or (not shortcut and not box and (control ~= "binding" or not gameplayAvailable())) then
        show("Open game chat, then hold to talk", 0.37, 0.15, 0.18, 2)
        return
    end

    if not C_Log or type(C_Log.LogMessage) ~= "function" or (box and not watch(box)) then
        show("Voice unavailable", 0.37, 0.15, 0.18, 2)
        return
    end
    local now = GetTime()
    lastId = math.max(lastId + 1, math.floor(now * 1000))
    session = {
        id = lastId, box = box, phase = "listening", deadline = now + HOLD_SECONDS,
        control = control, key = key, shortcut = shortcut,
    }
    local flushed, wrote = emit(lastId, "down")
    if flushed then
        show("Listening", 0.57, 0.16, 0.24)
    elseif wrote then
        cancel("Voice unavailable")
    else
        session = nil
        show("Voice unavailable", 0.37, 0.15, 0.18, 2)
    end
end

local function process(action)
    if emit(session.id, action) then
        session.phase = "processing"
        session.deadline = GetTime() + PROCESS_SECONDS
        show("Processing", 0.30, 0.24, 0.48)
    else
        cancel("Voice unavailable")
    end
end

local function slashOpensChat()
    return GetBindingAction("/", true) == "OPENCHATSLASH"
end

local function release(control)
    if not listening() or session.control ~= control then return end
    if GetTime() >= session.deadline then
        cancel("Hold timed out")
    elseif not session.box then
        local ok, bound = pcall(slashOpensChat)
        if not ok or not bound or not gameplayAvailable() then
            cancel(OPEN_HINT)
        elseif emit(session.id, "open") then
            session.phase = "opening"
            session.deadline = GetTime() + OPEN_SECONDS
            show("Opening chat", 0.30, 0.24, 0.48)
        else
            cancel("Voice unavailable")
        end
    elseif not focused(session.box) then
        cancel()
    else
        process("up")
    end
end

local function buttonIndex(binding)
    local index = C_GamePad.ButtonBindingToIndex(binding)
    if type(index) == "number" and index >= 0 and index % 1 == 0 then return index + 1 end
end

local function otherModifiersDown()
    return IsAltKeyDown() or IsShiftKeyDown() or (IsMetaKeyDown and IsMetaKeyDown())
end

local function sampleShortcut()
    local preset = shortcutsById[preferences.shortcut]
    local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
    if primary or secondary or not preset.face then return end
    local focus = GetCurrentKeyBoardFocus()
    local box = focus and focusedChat()
    if focus and not box then return end
    if not box and (not inWorld or WorldFrame and not WorldFrame:IsVisible()) then return end

    local gamePad = C_GamePad
    if not gamePad then return end
    local device
    if type(gamePad.GetActiveDeviceID) == "function" then device = gamePad.GetActiveDeviceID() end
    if device == nil then device = gamePad.GetCombinedDeviceID() end
    if type(device) ~= "number" or device < 0 or device % 1 ~= 0 then return end
    local faceIndex = buttonIndex(preset.face)
    local shoulderIndex = preset.shoulder and buttonIndex(preset.shoulder)
    if not faceIndex or preset.shoulder and (not shoulderIndex or shoulderIndex == faceIndex) then return end
    local state = gamePad.GetDeviceMappedState(device)
    local buttons = state and state.buttons
    if type(buttons) ~= "table" then return end
    local faceDown = buttons[faceIndex]
    local shoulderDown = shoulderIndex and buttons[shoulderIndex]
    if type(faceDown) ~= "boolean" or shoulderIndex and type(shoulderDown) ~= "boolean" then return end
    for i, down in pairs(buttons) do
        if i ~= faceIndex and i ~= shoulderIndex and down ~= false then return end
    end

    if otherModifiersDown() then return end
    if IsControlKeyDown() and not (shoulderDown and GetCVar("GamePadEmulateCtrl") == preset.shoulder) then return end
    if faceDown and (GetCVar("GamePadEmulateAlt") == preset.face
        or GetCVar("GamePadEmulateCtrl") == preset.face
        or GetCVar("GamePadEmulateShift") == preset.face) then return end

    local input = "neutral"
    if faceDown then
        input = (not shoulderIndex or shoulderDown) and "pressed" or "face"
    elseif shoulderDown then
        input = "shoulder"
    end
    if not box and input ~= "neutral" and (armed or listening()) and competingUI() then return end
    return input, box, device, faceIndex, shoulderIndex
end

local function samePad(scope, device, faceIndex, shoulderIndex)
    return scope.device == device and scope.face == faceIndex and scope.shoulder == shoulderIndex
end

local function prepareChat(request)
    if GetTime() >= request.deadline or not slashOpensChat() then return end
    local box = focusedChat()
    if not gameplayAvailable(box) then return end
    if request.shortcut then
        local input, _, device, faceIndex, shoulderIndex = sampleShortcut()
        if input ~= "neutral" or not samePad(request.shortcut, device, faceIndex, shoulderIndex) then return end
    elseif IsControlKeyDown() or otherModifiersDown() then
        return
    end
    if request.box and request.box ~= box then return end
    if not box then return "waiting" end
    if not watch(box) then return end
    request.box = box
    local text = box:GetText()
    if not request.slash then
        if text == "" then return "waiting" end
        if text ~= "/" or box:GetCursorPosition() ~= 1 then return end
        -- WoW can deliver the clear's OnTextChanged on the next frame.
        request.slash = "clearing"
        box:SetText("")
    end
    if focusedChat() ~= box or box:GetText() ~= "" then return end
    return request.slash == "cleared" and "ready" or "waiting"
end

local function pollShortcut()
    local recording = listening()
    if recording and not session.shortcut then return end
    local scope = recording and session.shortcut or armed
    local ok, input, box, device, faceIndex, shoulderIndex = pcall(sampleShortcut)
    local same = scope and scope.box == box and samePad(scope, device, faceIndex, shoulderIndex)
    if not ok or not input or (not same and (recording or input ~= "neutral")) then
        armed = nil
        voice.showWing(nil)
        if recording then cancel() end
        return
    end

    local onWing = not box and shoulderIndex and (input == "shoulder" or input == "pressed")
    voice.showWing(onWing and shortcutsById[preferences.shortcut] or nil, recording)
    if recording then
        if input == "neutral" then
            release("shortcut")
            if session and box then armed = scope end
        elseif session.remaining and session.remaining ~= input then
            cancel()
        elseif input ~= "pressed" then
            session.remaining = input
        end
    elseif input == "neutral" then
        if same then
            scope.readyAt = nil
        elseif not box or watch(box) then
            armed = { box = box, device = device, face = faceIndex, shoulder = shoulderIndex }
        else
            armed = nil
        end
    elseif input == "face" then
        armed = nil
    elseif input == "shoulder" then
        scope.readyAt = nil
    elseif not box and not scope.readyAt then
        scope.readyAt = GetTime() + GAMEPLAY_HOLD_SECONDS
    elseif box or GetTime() >= scope.readyAt then
        begin("shortcut", nil, scope)
        if not session then voice.showWing(nil) end
    end
end

local function physicalKey(binding)
    if not binding then return end
    for modifier in binding:gmatch("([^-]+)-") do
        if modifier ~= "ALT" and modifier ~= "CTRL" and modifier ~= "SHIFT" and modifier ~= "META" then break end
        binding = binding:sub(#modifier + 2)
    end
    local ok, down = pcall(IsKeyDown, binding, true)
    if ok and down == true then return binding end
end

local function bindingReleased(key, keyUp)
    if not key then return keyUp end
    local ok, down = pcall(IsKeyDown, key, true)
    if ok then return not down end
    return keyUp
end

local function checkBinding(keyUp)
    if not listening() or session.control ~= "binding" then return end
    session.keyUp = session.keyUp or bindingReleased(session.key, keyUp)
    if not session.keyUp then return end
    if not session.box and (IsControlKeyDown() or otherModifiersDown()) then return end
    release("binding")
end

local function tick()
    if session and session.phase == "opening" then
        local request = session
        local ok, state = pcall(prepareChat, request)
        if session ~= request then return end
        if not ok or not state then
            cancel(OPEN_HINT)
        elseif state == "ready" then
            process("ready")
        end
        return
    end
    if preferences.shortcut ~= OFF then pollShortcut() end
    local now = (session or noticeUntil) and GetTime()
    if session then
        if not session.box and not session.shortcut and not gameplayAvailable() then
            cancel()
        elseif session.box and not focused(session.box) then
            cancel()
        elseif session.quietUntil and now >= session.quietUntil then
            if session.box:GetText() ~= "" then voice.showReview(session.box) end
            session = nil
            show()
        elseif now >= session.deadline then
            cancel(session.phase == "listening" and "Hold timed out" or "No voice result")
        end
    end
    checkBinding()
    if noticeUntil and now >= noticeUntil then show() end
end

function RespecVoice_Hold(keystate)
    if keystate == "down" then
        local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
        begin("binding", physicalKey(primary) or physicalKey(secondary))
    elseif keystate == "up" then
        checkBinding(true)
    end
end

EventRegistry:RegisterCallback("UI.QueryStickyFocusFrames", function(self, request)
    if self:IsVisible() and focusedChat() then request:AddFrame(self) end
end, button)
button:SetScript("OnMouseDown", function(self, mouseButton)
    if mouseButton == "LeftButton" and self:IsVisible() then begin("mouse") end
end)
local function mouseUp(mouseButton)
    if mouseButton == "LeftButton" then release("mouse") end
end
button:SetScript("OnMouseUp", function(_, mouseButton) mouseUp(mouseButton) end)
button:SetScript("OnDragStart", function(self)
    if not listening() then self:StartMoving() end
end)
button:SetScript("OnDragStop", function(self)
    self:StopMovingOrSizing()
    self:SetUserPlaced(true)
end)

local function bindingLabel(key)
    return GetBindingText and GetBindingText(key, "KEY_") or key
end

local function shortcutHelp()
    local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
    local key = primary or secondary
    if key then
        local keys = bindingLabel(key)
        if primary and secondary then keys = keys .. " / " .. bindingLabel(secondary) end
        return "Your Hold to Talk binding (" .. keys .. ") overrides the preset. "
            .. "Clear it in Key Bindings to use a preset.\n\n" .. SHORTCUT_HELP
    end
    return SHORTCUT_HELP .. " Assign Hold to Talk in Key Bindings to use a custom shortcut."
end

button:SetScript("OnEnter", function(self)
    GameTooltip:SetOwner(self, "ANCHOR_TOPRIGHT")
    GameTooltip:SetText("Respec Voice")
    GameTooltip:AddLine("With chat focused, hold the microphone for live captions. Release to draft.", 1, 1, 1, true)
    if preferences then
        GameTooltip:AddLine("Selected preset · " .. shortcutsById[preferences.shortcut].label, 1, 1, 1)
        GameTooltip:AddLine(shortcutHelp(), 1, 1, 1, true)
    end
    GameTooltip:AddLine("Right-drag to move.", 1, 1, 1, true)
    GameTooltip:Show()
end)
button:SetScript("OnLeave", function() GameTooltip:Hide() end)
local function stop()
    resetShortcut()
    cancel()
end

local function loadPreferences()
    if type(RespecVoiceDB) ~= "table" then RespecVoiceDB = {} end
    preferences = RespecVoiceDB
    if type(preferences.showMicrophoneButton) ~= "boolean" then preferences.showMicrophoneButton = true end
    if not shortcutsById[preferences.shortcut] then
        preferences.shortcut = preferences.holdLeftFaceButton == false and OFF or DEFAULT
    end
    preferences.holdLeftFaceButton = nil
    button:SetShown(preferences.showMicrophoneButton)

    local settings = Settings
    if not settings or not settings.RegisterVerticalLayoutCategory or not settings.RegisterAddOnSetting
        or not settings.VarType or not settings.VarType.Boolean or not settings.Default or not settings.Default.True
        or not settings.CreateCheckbox or not settings.RegisterAddOnCategory then
        return
    end

    local category, layout = settings.RegisterVerticalLayoutCategory("Respec Voice")
    local showMic = settings.RegisterAddOnSetting(category, "RespecVoice_ShowMicrophoneButton",
        "showMicrophoneButton", preferences, settings.VarType.Boolean, "Show microphone button", settings.Default.True)
    showMic:SetValueChangedCallback(function(_, value) button:SetShown(value) end)
    settings.CreateCheckbox(category, showMic,
        "Show the movable microphone button. Open game chat and keep it focused while holding to talk.")

    if settings.RegisterProxySetting and settings.NotifyUpdate then
        if layout and CreateSettingsListSectionHeaderInitializer then
            layout:AddInitializer(CreateSettingsListSectionHeaderInitializer("Hold to talk  ·  Choose one"))
        end
        local function variable(id)
            return "RespecVoice_Shortcut_" .. id
        end
        for id, preset in ipairs(shortcutsById) do
            local choice = settings.RegisterProxySetting(category, variable(id), settings.VarType.Boolean,
                voice.shortcutLabel(preset), id == DEFAULT, function()
                    return preferences.shortcut == id
                end, function(checked)
                    local previous = preferences.shortcut
                    if checked and previous ~= id then
                        preferences.shortcut = id
                        resetShortcut()
                        publishShortcutChange()
                        settings.NotifyUpdate(variable(previous))
                    elseif not checked and previous == id then
                        C_Timer.After(0, function() settings.NotifyUpdate(variable(id)) end)
                    end
                end)
            settings.CreateCheckbox(category, choice, shortcutHelp)
        end
    end
    if layout and CreateSettingsListSectionHeaderInitializer then
        layout:AddInitializer(CreateSettingsListSectionHeaderInitializer("Release to review      " .. voice.reviewActions(8)))
    end
    settings.RegisterAddOnCategory(category)
end

controller:SetScript("OnHide", stop)
controller:RegisterEvent("ADDON_LOADED")
controller:RegisterEvent("GLOBAL_MOUSE_UP")
controller:RegisterEvent("PLAYER_ENTERING_WORLD")
controller:RegisterEvent("PLAYER_LEAVING_WORLD")
controller:RegisterEvent("PLAYER_LOGOUT")
controller:RegisterEvent("CVAR_UPDATE")
local inputEvents = {
    UPDATE_BINDINGS = true,
    GAME_PAD_CONNECTED = true,
    GAME_PAD_DISCONNECTED = true,
    GAME_PAD_CONFIGS_CHANGED = true,
}
for event in pairs(inputEvents) do
    pcall(controller.RegisterEvent, controller, event)
end
controller:SetScript("OnEvent", function(self, event, arg)
    if event == "ADDON_LOADED" then
        if arg == addonName then
            self:UnregisterEvent(event)
            loadPreferences()
            publishShortcutChange()
            self:SetScript("OnUpdate", tick)
        end
    elseif event == "GLOBAL_MOUSE_UP" then
        mouseUp(arg)
    elseif inputEvents[event] then
        resetShortcut()
        if session and session.control == "binding" and session.phase ~= "processing" then cancel() end
        publishShortcutChange()
    elseif event == "CVAR_UPDATE" then
        if type(arg) == "string" and arg:lower():match("^gamepademulate") then publishShortcutChange() end
    else
        inWorld = event == "PLAYER_ENTERING_WORLD"
        stop()
        publishShortcutChange()
    end
end)
show()
