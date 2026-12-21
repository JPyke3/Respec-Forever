local _, voice = ...

local function prompt()
    local frame = CreateFrame("Frame", nil, UIParent)
    frame:SetFrameStrata("HIGH")
    frame:SetClampedToScreen(true)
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
    frame:Hide()
    return frame
end

local function setPrompt(frame, text)
    frame.label:SetText(text)
    frame:SetSize(frame.label:GetStringWidth() + 26, 36)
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

function voice.reviewActions(yOffset)
    return glyph("PAD1", yOffset) .. " Send      " .. glyph("PAD2", yOffset) .. " Back"
end

local review = prompt()
setPrompt(review, voice.reviewActions())

function voice.showReview(box)
    review:Hide()
    review:ClearAllPoints()
    review.box = nil
    if not box or not gamepadUI() then return end
    if box ~= GetCurrentKeyBoardFocus() or box:GetText() == "" then return end
    review.box = box
    review:SetPoint("BOTTOMLEFT", box, "TOPLEFT", 0, 5)
    review:Show()
end

review:SetScript("OnUpdate", function(self)
    local box = self.box
    if box ~= GetCurrentKeyBoardFocus() or not box:IsVisible() or box:GetText() == "" then
        voice.showReview(nil)
    end
end)

local hold = prompt()
hold:SetPoint("BOTTOM", UIParent, "BOTTOM", 0, 116)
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

local function targetingSlot(preset)
    local page = GamepadMainActionBarFrame and GamepadMainActionBarFrame.PageUnit
    local bars = page and page.actionBars
    if not bars then return end
    local swapped = GetCVar("GamepadSwapTargetModifiers") == "1"
    local friendly = (preset.shoulder == "PADLSHOULDER") ~= swapped
    local bar = bars[friendly and "friendlyTargetingBar" or "hostileTargetingBar"]
    local slot = bar and bar.actionButtons and bar.actionButtons[keys[preset.face].slot]
    if slot and slot:IsVisible() and slot:GetEffectiveAlpha() > 0 and not slot:IsEnabled() then
        return slot
    end
end

function voice.showWing(preset, recording)
    if not preset or not preset.shoulder or not gamepadUI() then
        if hold.preset then
            hold.preset = nil
            hold:Hide()
            mic.slot = nil
            mic:ClearAllPoints()
            mic:Hide()
        end
        return
    end
    if hold.preset ~= preset or hold.recording ~= recording then
        hold.preset, hold.recording = preset, recording
        local message = recording and "Listening" or "Hold " .. preset.label
        setPrompt(hold, "|A:voicechat-icon-mic:21:21|a  " .. message)
        if recording then
            disc:SetVertexColor(0.57, 0.16, 0.24)
        else
            disc:SetVertexColor(0.05, 0.14, 0.20)
        end
        hold:Show()
    end
    local slot = targetingSlot(preset)
    if mic.slot == slot then return end
    mic.slot = slot
    mic:ClearAllPoints()
    if not slot then
        mic:Hide()
        return
    end
    local size = slot:GetWidth() * slot:GetEffectiveScale() / mic:GetEffectiveScale()
    mic:SetSize(size, size)
    icon:SetSize(size * 0.68, size * 0.68)
    mic:SetPoint("CENTER", slot)
    mic:Show()
end
