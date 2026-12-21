local _, voice = ...

local function prompt(text)
    local frame = CreateFrame("Frame", nil, UIParent)
    frame:SetFrameStrata("HIGH")
    local background = frame:CreateTexture(nil, "BACKGROUND")
    background:SetAllPoints()
    background:SetColorTexture(0.035, 0.029, 0.024, 0.94)
    for _, edge in ipairs({ "TOP", "BOTTOM" }) do
        local line = frame:CreateTexture(nil, "BORDER")
        line:SetPoint(edge .. "LEFT")
        line:SetPoint(edge .. "RIGHT")
        line:SetHeight(1)
        line:SetColorTexture(0.84, 0.64, 0.28, 0.85)
    end
    frame.label = frame:CreateFontString(nil, "ARTWORK", "GameFontHighlightLarge")
    frame.label:SetPoint("CENTER")
    frame.label:SetText(text)
    frame:SetSize(frame.label:GetStringWidth() + 26, math.max(36, frame.label:GetStringHeight() + 10))
    frame:Hide()
    return frame
end

local keys = {
    PADLSHOULDER = { name = "LB", atlas = "Gamepad_Ltr_LShoulder_64" },
    PADRSHOULDER = { name = "RB", atlas = "Gamepad_Ltr_RShoulder_64" },
    PAD3 = { name = "X", slot = 5 },
    PAD4 = { name = "Y", slot = 6 },
    PAD2 = { name = "B", slot = 7 },
    PAD1 = { name = "A", slot = 8 },
}

local function glyph(binding, yOffset)
    local key = keys[binding]
    local atlas = key.atlas or "gamepad-xbox1-button" .. key.name:lower() .. "-normal"
    if C_Texture and C_Texture.GetAtlasInfo and C_Texture.GetAtlasInfo(atlas) then
        return "|A:" .. atlas .. ":25:25:0:" .. (yOffset or 0) .. "|a"
    end
    return "|cffffd100" .. key.name .. "|r"
end

local function gamepadUI()
    return InputUtil and InputUtil.IsGamepadUIEnabled and InputUtil.IsGamepadUIEnabled()
end

function voice.shortcutLabel(preset)
    if not preset.shoulder then return preset.label end
    return glyph(preset.shoulder) .. " + " .. glyph(preset.face)
end

local function actions(yOffset, separator)
    return glyph("PAD1", yOffset) .. " Send" .. separator .. glyph("PAD2", yOffset) .. " Back"
end

function voice.reviewActions(yOffset)
    return actions(yOffset, "      ")
end

local function bounds(rect, frame)
    local x, y, w, h = frame:GetRect()
    if not x or not y or not w or not h or w <= 0 or h <= 0 then return end
    local scale = frame:GetEffectiveScale() / UIParent:GetEffectiveScale()
    rect.left, rect.bottom = x * scale, y * scale
    rect.right, rect.top = (x + w) * scale, (y + h) * scale
    return true
end

local function place(frame, x, y)
    if frame.lastX == x and frame.lastY == y then return end
    frame.lastX, frame.lastY = x, y
    if not x then
        frame:Hide()
        return
    end
    frame:ClearAllPoints()
    frame:SetPoint("BOTTOMLEFT", UIParent, "BOTTOMLEFT", x, y)
    frame:Show()
end

local gap = 6
local chat, editor, tab, legend = {}, {}, {}, {}
local function nativeReviewVisible(history)
    local hints = history and history.FloatingChatFrameinputLegend
    return hints and hints:IsVisible() and hints:GetEffectiveAlpha() > 0 and bounds(legend, hints)
        and legend.left >= -0.5 and legend.right <= UIParent:GetWidth() + 0.5
        and legend.bottom >= -0.5 and legend.top <= editor.bottom + 0.5
end

local function fit(w, h, left, bottom, right, top)
    if right - left < w or top - bottom < h then return end
    local x = math.max(left, math.min(right - w, (chat.left + chat.right - w) / 2))
    local y = math.max(bottom, math.min(top - h, (chat.bottom + chat.top - h) / 2))
    if x + w + gap <= editor.left or x >= editor.right + gap
        or y + h + gap <= editor.bottom or y >= editor.top + gap then
        return x, y
    end
    if editor.top + gap + h <= top then return x, editor.top + gap end
    if editor.bottom - gap - h >= bottom then return x, editor.bottom - gap - h end
    if editor.right + gap + w <= right then return editor.right + gap, y end
    if editor.left - gap - w >= left then return editor.left - gap - w, y end
end

local function reviewPosition(frame)
    local w, h = frame:GetWidth(), frame:GetHeight()
    local width, height = UIParent:GetWidth(), UIParent:GetHeight()
    local x, y = fit(w, h, 0, math.max(0, chat.top + gap), width, height)
    if x then return x, y end
    x, y = fit(w, h, 0, 0, width, math.min(height, chat.bottom - gap))
    if x then return x, y end
    x, y = fit(w, h, math.max(0, chat.right + gap), 0, width, height)
    if x then return x, y end
    return fit(w, h, 0, 0, math.min(width, chat.left - gap), height)
end

local row, stack = prompt(voice.reviewActions()), prompt(actions(nil, "\n"))
local review = CreateFrame("Frame", nil, UIParent)
review:Hide()
local function updateReview()
    local box = review.box
    if not box or box ~= GetCurrentKeyBoardFocus() or not box:IsVisible() or box:GetText() == "" or not gamepadUI() then
        review.box = nil
        review:Hide()
        place(row)
        place(stack)
        return
    end
    local history = box.chatFrame
    local needed = bounds(editor, box) and not nativeReviewVisible(history) and bounds(chat, history or box)
    local x, y
    if needed then
        local name = history and history:GetName()
        local chatTab = name and _G[name .. "Tab"]
        if chatTab and chatTab:IsVisible() and bounds(tab, chatTab) then
            chat.top = math.max(chat.top, tab.top)
        end
        x, y = reviewPosition(row)
    end
    place(row, x, y)
    if needed and not x then
        place(stack, reviewPosition(stack))
    else
        place(stack)
    end
end
review:SetScript("OnUpdate", updateReview)

function voice.showReview(box)
    review.box = box
    if box then review:Show() end
    updateReview()
end

local listening = prompt("|A:voicechat-icon-mic:21:21|a  Listening")
local mic = CreateFrame("Frame", nil, UIParent)
mic:SetFrameStrata("HIGH")
mic:Hide()
local disc = mic:CreateTexture(nil, "BACKGROUND")
disc:SetTexture("Interface\\CharacterFrame\\TempPortraitAlphaMask")
disc:SetAllPoints()
local rim = mic:CreateTexture(nil, "BORDER")
rim:SetAtlas("gamepad-actionbar-circleslot-border-normal")
rim:SetAllPoints()
local icon = mic:CreateTexture(nil, "ARTWORK")
icon:SetAtlas("voicechat-icon-mic")
icon:SetPoint("CENTER")

local function targetingBar(preset)
    local page = GamepadMainActionBarFrame and GamepadMainActionBarFrame.PageUnit
    local bars = page and page.actionBars
    if not bars then return end
    local swapped = GetCVar("GamepadSwapTargetModifiers") == "1"
    local friendly = (preset.shoulder == "PADLSHOULDER") ~= swapped
    local bar = bars[friendly and "friendlyTargetingBar" or "hostileTargetingBar"]
    if bar and bar:IsVisible() and bar:GetEffectiveAlpha() > 0 then return bar end
end

local wing, action = {}, {}
local function listeningPosition(bar)
    if not bounds(wing, bar) then return end
    for _, button in pairs(bar.actionButtons) do
        if button:IsVisible() and button:GetEffectiveAlpha() > 0 and bounds(action, button) then
            wing.top = math.max(wing.top, action.top)
        end
    end
    local w, h = listening:GetWidth(), listening:GetHeight()
    local maxX = UIParent:GetWidth() - w
    local y = wing.top + gap
    if maxX < 0 or y < 0 or y + h > UIParent:GetHeight() then return end
    return math.max(0, math.min(maxX, (wing.left + wing.right - w) / 2)), y
end

function voice.showWing(preset, recording)
    local bar = preset and preset.shoulder and gamepadUI() and targetingBar(preset)
    if bar and bar.actionButtons and recording then
        place(listening, listeningPosition(bar))
    else
        place(listening)
    end
    local slot = bar and bar.actionButtons and bar.actionButtons[keys[preset.face].slot]
    if not slot or not slot:IsVisible() or slot:GetEffectiveAlpha() <= 0 or slot:IsEnabled() then
        if mic.slot then
            mic.slot = nil
            mic:ClearAllPoints()
            mic:Hide()
        end
        return
    end
    if mic.slot ~= slot or mic.recording ~= recording then
        mic.recording = recording
        if recording then
            disc:SetVertexColor(0.57, 0.16, 0.24)
        else
            disc:SetVertexColor(0.05, 0.14, 0.20)
        end
    end
    local size = math.min(slot:GetWidth(), slot:GetHeight()) * slot:GetEffectiveScale() / mic:GetEffectiveScale()
    if mic.size ~= size then
        mic.size = size
        mic:SetSize(size, size)
        icon:SetSize(size * 0.68, size * 0.68)
    end
    if mic.slot ~= slot then
        mic.slot = slot
        mic:ClearAllPoints()
        mic:SetPoint("CENTER", slot)
        mic:Show()
    end
end
