BINDING_HEADER_RESPECVOICE = "Respec Voice"
BINDING_NAME_RESPECVOICE_HOLD = "Hold to Talk"

local HOLD_SECONDS = 30
local PROCESS_SECONDS = 75
local CHAR_QUIET_SECONDS = 0.25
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

local held, session, noticeUntil, tick
local lastId = 0
local watched = setmetatable({}, { __mode = "k" })

local function show(message, r, g, b, seconds)
    face:SetColorTexture(r or 0.13, g or 0.12, b or 0.16, 0.95)
    caption:SetText(message or "")
    badge:SetSize(caption:GetStringWidth() + 20, 26)
    badge:SetShown(message ~= nil)
    noticeUntil = seconds and GetTime() + seconds or nil
    if session or (held and held.key) or noticeUntil then
        button:SetScript("OnUpdate", tick)
    end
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

local function focused(box)
    return box:IsVisible() and box:HasFocus() and GetCurrentKeyBoardFocus() == box
end

local function openChat()
    local chat = ChatFrameUtil
    local active = chat and chat.GetActiveWindow or ChatEdit_GetActiveWindow
    local choose = chat and chat.ChooseBoxForSend or ChatEdit_ChooseBoxForSend
    local activate = chat and chat.ActivateChat or ChatEdit_ActivateChat
    local box = active()
    local focus = GetCurrentKeyBoardFocus()
    if focus and focus ~= box then return end
    if not box then box = choose() end
    if box and not focused(box) then activate(box) end
    if box and focused(box) then return box end
end

local function cancelForBox(box)
    if session and session.box == box then cancel() end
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
    if watched[box] then return end
    box:HookScript("OnEditFocusLost", cancelForBox)
    box:HookScript("OnHide", cancelForBox)
    box:HookScript("OnMouseDown", cancelForBox)
    box:HookScript("OnKeyDown", cancelForBox)
    box:HookScript("OnTextChanged", textChanged)
    watched[box] = true
end

local function begin(control, key)
    if held or not button:IsVisible() then return end
    held = { control = control, key = key }
    cancel()
    if not C_Log or type(C_Log.LogMessage) ~= "function" then
        show("Voice unavailable", 0.37, 0.15, 0.18, 2)
        return
    end

    local ok, box = pcall(openChat)
    if not ok or not box then
        show("Focus game chat to talk", 0.37, 0.15, 0.18, 2)
        return
    end

    watch(box)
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

local function physicalKey(binding)
    if not binding then return end
    for modifier in binding:gmatch("([^-]+)-") do
        if modifier ~= "ALT" and modifier ~= "CTRL" and modifier ~= "SHIFT" and modifier ~= "META" then break end
        binding = binding:sub(#modifier + 2)
    end
    local ok, down = pcall(IsKeyDown, binding, true)
    if ok and down == true then return binding end
end

tick = function(self)
    local now = GetTime()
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
    if not session and not (held and held.key) and not noticeUntil then
        self:SetScript("OnUpdate", nil)
    end
end

function RespecVoice_Hold(keystate)
    if keystate == "down" and not held then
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
    GameTooltip:AddLine("Hold to talk. Release to draft.", 1, 1, 1)
    GameTooltip:AddLine("Right-drag to move. Bind Hold to Talk in Key Bindings.", 1, 1, 1, true)
    GameTooltip:Show()
end)
button:SetScript("OnLeave", function() GameTooltip:Hide() end)
local function stop()
    held = nil
    cancel()
end
button:SetScript("OnHide", stop)
button:RegisterEvent("GLOBAL_MOUSE_UP")
button:RegisterEvent("PLAYER_LEAVING_WORLD")
button:RegisterEvent("PLAYER_LOGOUT")
button:SetScript("OnEvent", function(_, event, mouseButton)
    if event == "GLOBAL_MOUSE_UP" then mouseUp(mouseButton) else stop() end
end)
show()
