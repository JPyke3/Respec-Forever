local focus, swapped, gamepad
local frames = {}
local function noop() end
local function region()
    return {
        SetPoint = function(self, _, anchor) self.anchor = anchor end,
        ClearAllPoints = function(self) self.anchor = nil end,
        SetFrameStrata = noop, SetClampedToScreen = noop,
        SetAllPoints = noop, SetColorTexture = noop, SetHeight = noop, SetVertexColor = noop, SetTexture = noop,
        SetAtlas = function(self, atlas) self.atlas = atlas end,
        SetSize = function(self, w, h) self.width, self.height = w, h end,
        GetEffectiveScale = function() return 1 end,
        SetText = function(self, text) self.text = text end,
        GetStringWidth = function(self) return #self.text * 7 end,
        CreateTexture = function(self)
            local texture = region()
            self[#self + 1] = texture
            return texture
        end,
        CreateFontString = function() return region() end,
        SetScript = function(self, name, fn) self[name] = fn end,
        Hide = function(self) self.shown = false end,
        Show = function(self) self.shown = true end,
    }
end

UIParent = {}
function CreateFrame(kind, name, parent)
    assert(kind == "Frame" and not name and parent == UIParent, "voice prompts must be independent of native buttons")
    local frame = region()
    frames[#frames + 1] = frame
    return frame
end
function GetCurrentKeyBoardFocus() return focus end
function GetCVar(name)
    assert(name == "GamepadSwapTargetModifiers")
    return swapped and "1" or "0"
end
InputUtil = { IsGamepadUIEnabled = function() return gamepad end }
C_Texture = { GetAtlasInfo = function() return {} end }

local voice = {}
assert(loadfile("armada/assets/RespecVoice/Controller.lua"))("RespecVoice", voice)

local function visible()
    local labels, mic = {}, nil
    for _, frame in ipairs(frames) do
        if frame.shown then
            if frame.OnUpdate then frame:OnUpdate() end
            if frame.shown then
                if frame.label then labels[#labels + 1] = frame.label.text end
                for _, texture in ipairs(frame) do
                    if texture.atlas == "voicechat-icon-mic" then mic = frame.anchor end
                end
            end
        end
    end
    return table.concat(labels), mic
end
local function slot()
    return {
        IsEnabled = function(self) return self.enabled end,
        IsVisible = function(self) return not self.hidden end,
        GetEffectiveAlpha = function(self) return self.transparent and 0 or 1 end,
        GetEffectiveScale = function() return 1 end,
        GetWidth = function() return 30 end,
    }
end

local lbX = { shoulder = "PADLSHOULDER", face = "PAD3", label = "LB + X" }
local rbY = { shoulder = "PADRSHOULDER", face = "PAD4", label = "RB + Y" }
local rbB = { shoulder = "PADRSHOULDER", face = "PAD2", label = "RB + B" }
local friendly = { [5] = slot(), [6] = slot(), [7] = slot() }
local hostile = { [5] = slot(), [6] = slot(), [7] = slot() }
local function check(preset, anchor)
    voice.showWing(preset)
    local text, mic = visible()
    assert(mic == anchor, "the mic must only cover the selected disabled slot")
    if preset and preset.shoulder and gamepad then
        assert(text:find("Hold " .. preset.label, 1, true))
    else
        assert(text == "")
    end
end
assert(voice.shortcutLabel(lbX):find("LShoulder_64.-buttonx%-normal"))
assert(voice.shortcutLabel(rbY):find("RShoulder_64.-buttony%-normal"))
assert(voice.shortcutLabel(rbB):find("RShoulder_64.-buttonb%-normal"))
assert(voice.shortcutLabel({ label = "Off" }) == "Off")
check(lbX)
gamepad = true
check(lbX)
GamepadMainActionBarFrame = { PageUnit = { actionBars = {
    friendlyTargetingBar = { actionButtons = friendly },
    hostileTargetingBar = { actionButtons = hostile },
} } }
check(lbX, friendly[5])
voice.showWing(lbX, true)
assert(visible():find("Listening"))
friendly[5].enabled = true
check(lbX)
friendly[5].enabled, friendly[5].hidden = false, true
check(lbX)
friendly[5].hidden, friendly[5].transparent = false, true
check(lbX)
check(rbY, hostile[6])
check(rbB, hostile[7])
swapped = true
check(rbY, friendly[6])
check(lbX, hostile[5])
check({ face = "PAD3", label = "X alone" })
check(nil)

local box = {
    GetText = function(self) return self.text end,
    IsVisible = function(self) return not self.hidden end,
    text = "Check the draft",
}
voice.showReview(box)
assert(visible() == "")
focus = box
voice.showReview(box)
local text = visible()
assert(text:find("buttona%-normal.-Send") and text:find("buttonb%-normal.-Back"))
focus = nil
assert(visible() == "")
focus = box
assert(visible() == "", "refocusing must not revive a stale draft prompt")
voice.showReview(box)
box.text = ""
assert(visible() == "")
voice.showReview(box)
assert(visible() == "")
box.text = "Another draft"
voice.showReview(box)
box.hidden = true
assert(visible() == "")
box.hidden = false
voice.showReview(box)
voice.showReview(nil)
assert(visible() == "")
gamepad = false
voice.showReview(box)
assert(visible() == "")
print("Respec Voice controller prompts passed")
