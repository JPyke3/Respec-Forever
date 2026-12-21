local addonName = ...

BINDING_HEADER_RESPECVOICE = "Respec Voice"
BINDING_NAME_RESPECVOICE_HOLD = "Hold to Talk"

local HOLD_SECONDS = 30
local PROCESS_SECONDS = 75
local CHAR_QUIET_SECONDS = 0.25
local WEST_BUTTON = "PAD3"
local GAMEPLAY_HOLD_SECONDS = 0.45
local OPEN_SECONDS = 2
local OPEN_HINT = "Open chat and hold again"
local WEST_HELP = "During gameplay, hold the left face button alone until Listening appears. Release to draft in chat. "
    .. "Tap for the usual action. A hold can also trigger it. If the button opens Chat Channels, use the microphone in chat. "
    .. "A custom Hold to Talk binding overrides this shortcut."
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

local held, session, noticeUntil, westArmed
local preferences, inWorld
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

local function cancel(message)
    if held and held.west then held = nil end
    if not session then return end
    local id = session.id
    session = nil
    if not emit(id, "cancel") then message = "Voice unavailable" end
    if message then
        show(message, 0.37, 0.15, 0.18, 2)
    else
        show()
    end
end

local function resetWest()
    westArmed = nil
    if (held and held.west) or (session and session.phase == "opening") then cancel() end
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
    if westArmed and westArmed.box == box then westArmed = nil end
    cancelForBox(box)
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
    if session.phase == "listening" or not userInput then
        cancel()
    else
        -- Printable WM_CHAR arrives without OnKeyDown. Let the full batch reach chat.
        session.quietUntil = GetTime() + CHAR_QUIET_SECONDS
    end
end

local function watch(box)
    if watched[box] == nil then
        watched[box] = pcall(function()
            box:HookScript("OnEditFocusLost", leaveBox)
            box:HookScript("OnHide", leaveBox)
            box:HookScript("OnMouseDown", cancelForBox)
            box:HookScript("OnKeyDown", cancelForBox)
            box:HookScript("OnTextChanged", textChanged)
        end)
    end
    return watched[box]
end

local function begin(control, key, west)
    if not west then resetWest() end
    if held or not controller:IsVisible() then return end
    cancel()
    held = { control = control, key = key, west = west }

    local ok, box = true, west and west.box
    if not west then ok, box = pcall(focusedChat) end
    if not ok or (not west and not box) then
        show("Open game chat, then hold to talk", 0.37, 0.15, 0.18, 2)
        return
    end

    if not C_Log or type(C_Log.LogMessage) ~= "function" or (box and not watch(box)) then
        show("Voice unavailable", 0.37, 0.15, 0.18, 2)
        return
    end
    local now = GetTime()
    lastId = math.max(lastId + 1, math.floor(now * 1000))
    session = { id = lastId, box = box, phase = "listening", deadline = now + HOLD_SECONDS }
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
    if not held or held.control ~= control then return end
    local west = held.west
    held = nil
    if not session then return end
    if GetTime() >= session.deadline then
        cancel("Hold timed out")
    elseif not session.box then
        local ok, bound = pcall(slashOpensChat)
        if not ok or not bound then
            cancel(OPEN_HINT)
        elseif emit(session.id, "open") then
            session.phase = "opening"
            session.deadline = GetTime() + OPEN_SECONDS
            session.west = west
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

local function sampleWest(opening)
    local focus = GetCurrentKeyBoardFocus()
    local box = focus and focusedChat()
    if focus and not box then return end
    local gameplay = not box or opening
    if gameplay and (not inWorld or WorldFrame and not WorldFrame:IsVisible()) then return end

    local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
    if primary ~= nil or secondary ~= nil then return end
    if IsAltKeyDown() or IsControlKeyDown() or IsShiftKeyDown() or (IsMetaKeyDown and IsMetaKeyDown()) then return end

    local gamePad = C_GamePad
    if not gamePad then return end
    local device
    if type(gamePad.GetActiveDeviceID) == "function" then device = gamePad.GetActiveDeviceID() end
    if device == nil then device = gamePad.GetCombinedDeviceID() end
    if type(device) ~= "number" or device < 0 or device % 1 ~= 0 then return end
    local index = gamePad.ButtonBindingToIndex(WEST_BUTTON)
    if type(index) ~= "number" or index < 0 or index % 1 ~= 0 then return end
    index = index + 1
    local state = gamePad.GetDeviceMappedState(device)
    local buttons = state and state.buttons
    if type(buttons) ~= "table" then return end
    local westDown = buttons[index]
    if westDown ~= true and westDown ~= false then return end
    if westDown and (GetCVar("GamePadEmulateAlt") == WEST_BUTTON
        or GetCVar("GamePadEmulateCtrl") == WEST_BUTTON
        or GetCVar("GamePadEmulateShift") == WEST_BUTTON) then
        return
    end
    for i, down in pairs(buttons) do
        if i ~= index and down ~= false then return end
    end
    if gameplay and (opening or held or westArmed and westDown) and competingUI(box and box.chatFrame) then return end
    return box, device, index, westDown == true
end

local function prepareChat(request)
    if GetTime() >= request.deadline or not slashOpensChat() then return end
    local box, device, index, down = sampleWest(true)
    if device ~= request.west.device or index ~= request.west.index or down then return end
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

local function pollWest()
    if held and not held.west then return end
    local ok, box, device, index, down = pcall(sampleWest)
    if not ok or not device then
        resetWest()
        return
    end

    local scope = held and held.west or westArmed
    local sameScope = scope and box == scope.box and device == scope.device and index == scope.index
    if held then
        if not sameScope then
            resetWest()
        elseif not down then
            release("west")
            if session and box then westArmed = scope end
        end
    elseif not down then
        if sameScope then
            scope.readyAt = nil
        else
            westArmed = (not box or watch(box)) and { box = box, device = device, index = index } or nil
        end
    elseif not sameScope then
        westArmed = nil
    elseif not box and not scope.readyAt then
        scope.readyAt = GetTime() + GAMEPLAY_HOLD_SECONDS
    elseif box or GetTime() >= scope.readyAt then
        westArmed = nil
        begin("west", nil, scope)
        if not session then held = nil end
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
    if preferences.holdLeftFaceButton then pollWest() end
    local now = (session or noticeUntil) and GetTime()
    if session then
        if session.box and not focused(session.box) then
            cancel()
        elseif session.quietUntil and now >= session.quietUntil then
            session = nil
            show()
        elseif now >= session.deadline then
            cancel(session.phase == "listening" and "Hold timed out" or "No voice result")
        end
    end
    if held and held.key then
        -- A focused edit box can consume the binding's ordinary key-up.
        local ok, down = pcall(IsKeyDown, held.key, true)
        if ok and down ~= true then release("binding") end
    end
    if noticeUntil and now >= noticeUntil then show() end
end

function RespecVoice_Hold(keystate)
    if keystate == "down" and (not held or held.west) then
        local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
        begin("binding", physicalKey(primary) or physicalKey(secondary))
    elseif keystate == "up" then
        release("binding")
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
    if not held then self:StartMoving() end
end)
button:SetScript("OnDragStop", function(self)
    self:StopMovingOrSizing()
    self:SetUserPlaced(true)
end)
button:SetScript("OnEnter", function(self)
    GameTooltip:SetOwner(self, "ANCHOR_TOPRIGHT")
    GameTooltip:SetText("Respec Voice")
    GameTooltip:AddLine("With chat focused, hold the microphone for live captions. Release to draft.", 1, 1, 1, true)
    if preferences and preferences.holdLeftFaceButton then GameTooltip:AddLine(WEST_HELP, 1, 1, 1, true) end
    GameTooltip:AddLine("Right-drag to move. Bind Hold to Talk in Key Bindings.", 1, 1, 1, true)
    GameTooltip:Show()
end)
button:SetScript("OnLeave", function() GameTooltip:Hide() end)
local function stop()
    westArmed = nil
    held = nil
    cancel()
end

local function loadPreferences()
    if type(RespecVoiceDB) ~= "table" then RespecVoiceDB = {} end
    preferences = RespecVoiceDB
    if type(preferences.showMicrophoneButton) ~= "boolean" then preferences.showMicrophoneButton = true end
    if type(preferences.holdLeftFaceButton) ~= "boolean" then preferences.holdLeftFaceButton = true end
    button:SetShown(preferences.showMicrophoneButton)

    local settings = Settings
    if not settings or not settings.RegisterVerticalLayoutCategory or not settings.RegisterAddOnSetting
        or not settings.VarType or not settings.VarType.Boolean or not settings.Default or not settings.Default.True
        or not settings.CreateCheckbox or not settings.RegisterAddOnCategory then
        return
    end

    local category = settings.RegisterVerticalLayoutCategory("Respec Voice")
    local showMic = settings.RegisterAddOnSetting(category, "RespecVoice_ShowMicrophoneButton",
        "showMicrophoneButton", preferences, settings.VarType.Boolean, "Show microphone button", settings.Default.True)
    showMic:SetValueChangedCallback(function(_, value) button:SetShown(value) end)
    settings.CreateCheckbox(category, showMic,
        "Show the movable microphone button. Open game chat and keep it focused while holding to talk.")

    local holdLeft = settings.RegisterAddOnSetting(category, "RespecVoice_HoldLeftFaceButton",
        "holdLeftFaceButton", preferences, settings.VarType.Boolean, "Hold left face button to talk", settings.Default.True)
    holdLeft:SetValueChangedCallback(function(_, value)
        if not value then resetWest() end
    end)
    settings.CreateCheckbox(category, holdLeft, WEST_HELP)
    settings.RegisterAddOnCategory(category)
end

controller:SetScript("OnHide", stop)
controller:RegisterEvent("ADDON_LOADED")
controller:RegisterEvent("GLOBAL_MOUSE_UP")
controller:RegisterEvent("PLAYER_ENTERING_WORLD")
controller:RegisterEvent("PLAYER_LEAVING_WORLD")
controller:RegisterEvent("PLAYER_LOGOUT")
local westEvents = {
    UPDATE_BINDINGS = true,
    GAME_PAD_CONNECTED = true,
    GAME_PAD_DISCONNECTED = true,
    GAME_PAD_CONFIGS_CHANGED = true,
}
for event in pairs(westEvents) do
    pcall(controller.RegisterEvent, controller, event)
end
controller:SetScript("OnEvent", function(self, event, arg)
    if event == "ADDON_LOADED" then
        if arg == addonName then
            self:UnregisterEvent(event)
            loadPreferences()
            self:SetScript("OnUpdate", tick)
        end
    elseif event == "GLOBAL_MOUSE_UP" then
        mouseUp(arg)
    elseif westEvents[event] then
        resetWest()
    else
        inWorld = event == "PLAYER_ENTERING_WORLD"
        stop()
    end
end)
show()
