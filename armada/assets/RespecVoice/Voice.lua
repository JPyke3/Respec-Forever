BINDING_HEADER_RESPECVOICE = "Respec Voice"
BINDING_NAME_RESPECVOICE_HOLD = "Hold to Talk"

local HOLD_SECONDS = 30
local PROCESS_SECONDS = 75
local CHAR_QUIET_SECONDS = 0.25
local WEST_BUTTON = "PAD3"
local PAD = "RespecVoice pad " .. string.rep("x", 500)
local PAD_LINES = math.ceil(61440 / (500 + 29))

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

local badge = CreateFrame("Frame", nil, button)
badge:SetPoint("BOTTOM", button, "TOP", 0, 5)
badge:SetClampedToScreen(true)
local backdrop = badge:CreateTexture(nil, "BACKGROUND")
backdrop:SetAllPoints()
backdrop:SetColorTexture(0.07, 0.06, 0.09, 0.96)
local caption = badge:CreateFontString(nil, "ARTWORK", "GameFontNormal")
caption:SetPoint("CENTER")

local held, session, noticeUntil, westArmed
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
    if held and held.west then cancel() end
end

local function focused(box)
    return box:IsVisible() and box:HasFocus() and GetCurrentKeyBoardFocus() == box
end

local function activeChat()
    local active = ChatFrameUtil and ChatFrameUtil.GetActiveWindow or ChatEdit_GetActiveWindow
    return active()
end

local function openChat()
    local chat = ChatFrameUtil
    local choose = chat and chat.ChooseBoxForSend or ChatEdit_ChooseBoxForSend
    local activate = chat and chat.ActivateChat or ChatEdit_ActivateChat
    local box = activeChat()
    local focus = GetCurrentKeyBoardFocus()
    if focus and focus ~= box then return end
    if not box then box = choose() end
    if box and not focused(box) then activate(box) end
    if box and focused(box) then return box end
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
    if held or not button:IsVisible() then return end
    cancel()
    held = { control = control, key = key, west = west }
    if not C_Log or type(C_Log.LogMessage) ~= "function" then
        show("Voice unavailable", 0.37, 0.15, 0.18, 2)
        return
    end

    local ok, box = true, west and west.box
    if not west then ok, box = pcall(openChat) end
    if not ok or not box then
        show("Focus game chat to talk", 0.37, 0.15, 0.18, 2)
        return
    end

    if not watch(box) then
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

local function release(control)
    if not held or held.control ~= control then return end
    held = nil
    if not session then return end
    if GetTime() >= session.deadline then
        cancel("Hold timed out")
    elseif not focused(session.box) then
        cancel()
    elseif emit(session.id, "up") then
        session.phase = "processing"
        session.deadline = GetTime() + PROCESS_SECONDS
        show("Processing", 0.30, 0.24, 0.48)
    else
        cancel("Voice unavailable")
    end
end

local function sampleWest()
    local focus = GetCurrentKeyBoardFocus()
    if not focus then return end
    local box = activeChat()
    if box ~= focus or not focused(box) then return end

    local primary, secondary = GetBindingKey("RESPECVOICE_HOLD")
    if primary ~= nil or secondary ~= nil then return end
    if IsAltKeyDown() or IsControlKeyDown() or IsShiftKeyDown() then return end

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
    return box, device, index, westDown == true
end

local function pollWest()
    if held and not held.west then return end
    local ok, box, device, index, down = pcall(sampleWest)
    if not ok or not box then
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
            if session then westArmed = scope end
        end
    elseif not down then
        if not sameScope then
            westArmed = watch(box) and { box = box, device = device, index = index } or nil
        end
    else
        westArmed = nil
        if sameScope then
            begin("west", nil, scope)
            if not session then held = nil end
        end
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
    pollWest()
    local now = (session or noticeUntil) and GetTime()
    if session then
        if not focused(session.box) then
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

button:SetScript("OnMouseDown", function(_, mouseButton)
    if mouseButton == "LeftButton" then begin("mouse") end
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
    GameTooltip:AddLine("Hold to see live captions. Release to draft.", 1, 1, 1)
    GameTooltip:AddLine("With Hold to Talk unbound, hold the west face button by itself in focused game chat.", 1, 1, 1, true)
    GameTooltip:AddLine("Right-drag to move. Bind Hold to Talk in Key Bindings.", 1, 1, 1, true)
    GameTooltip:Show()
end)
button:SetScript("OnLeave", function() GameTooltip:Hide() end)
local function stop()
    westArmed = nil
    held = nil
    cancel()
end
button:SetScript("OnHide", stop)
button:RegisterEvent("GLOBAL_MOUSE_UP")
button:RegisterEvent("PLAYER_LEAVING_WORLD")
button:RegisterEvent("PLAYER_LOGOUT")
local westEvents = {
    UPDATE_BINDINGS = true,
    GAME_PAD_CONNECTED = true,
    GAME_PAD_DISCONNECTED = true,
    GAME_PAD_CONFIGS_CHANGED = true,
}
for event in pairs(westEvents) do
    pcall(button.RegisterEvent, button, event)
end
button:SetScript("OnEvent", function(_, event, mouseButton)
    if event == "GLOBAL_MOUSE_UP" then
        mouseUp(mouseButton)
    elseif westEvents[event] then
        resetWest()
    else
        stop()
    end
end)
button:SetScript("OnUpdate", tick)
show()
