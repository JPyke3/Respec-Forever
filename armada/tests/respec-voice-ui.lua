local focus, swapped, gamepad
local frames = {}
local function noop() end

local function pointOffset(point, width, height)
    local x = point:find("LEFT") and 0 or point:find("RIGHT") and width or width / 2
    local y = point:find("BOTTOM") and 0 or point:find("TOP") and height or height / 2
    return x, y
end

local function getRect(self)
    if not self.anchor then return self.left, self.bottom, self.width, self.height end
    local x, y, w, h = self.anchor:GetRect()
    local scale = self.anchor:GetEffectiveScale() / self:GetEffectiveScale()
    local ax, ay = pointOffset(self.relativePoint, w, h)
    local dx, dy = pointOffset(self.point, self.width, self.height)
    x, y = (x + ax) * scale + self.x - dx, (y + ay) * scale + self.y - dy
    if self.clamped then
        x = math.max(0, math.min(x, UIParent.width - self.width))
        y = math.max(0, math.min(y, UIParent.height - self.height))
    end
    return x, y, self.width, self.height
end

local function region(left, bottom, width, height, scale)
    return {
        left = left, bottom = bottom, width = width, height = height, scale = scale,
        SetPoint = function(self, point, anchor, relativePoint, x, y)
            self.point, self.anchor, self.relativePoint = point, anchor, relativePoint or point
            self.x, self.y = x or 0, y or 0
        end,
        ClearAllPoints = function(self) self.anchor = nil end,
        SetFrameStrata = noop,
        SetClampedToScreen = function(self, clamped) self.clamped = clamped end,
        SetAllPoints = noop, SetColorTexture = noop, SetHeight = noop, SetVertexColor = noop, SetTexture = noop,
        SetAtlas = function(self, atlas) self.atlas = atlas end,
        SetSize = function(self, w, h) self.width, self.height = w, h end,
        GetRect = getRect,
        GetName = function(self) return self.name end,
        GetWidth = function(self) return self.width end,
        GetHeight = function(self) return self.height end,
        GetEffectiveScale = function(self) return self.scale or UIParent.scale end,
        GetEffectiveAlpha = function(self) return self.transparent and 0 or 1 end,
        IsEnabled = function(self) return self.enabled end,
        IsVisible = function(self) return not self.hidden end,
        SetText = function(self, text) self.text = text end,
        GetStringWidth = function(self)
            local widest = 0
            for line in self.text:gmatch("[^\n]+") do
                widest = math.max(widest, #(line:gsub("|A:.-|a", "***")) * 7)
            end
            return widest
        end,
        GetStringHeight = function(self) return self.text:find("\n") and 50 or 25 end,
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

UIParent = region(0, 0, 864, 486, 0.8)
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
    for _, frame in ipairs(frames) do
        if frame.shown and frame.OnUpdate then frame:OnUpdate() end
    end
    local label, mic
    for _, frame in ipairs(frames) do
        if frame.shown then
            if frame.label then
                assert(not label, "only one prompt should be visible")
                label = frame
            end
            for _, texture in ipairs(frame) do
                if texture.atlas == "voicechat-icon-mic" then mic = frame end
            end
        end
    end
    return label, mic
end

local function edges(frame)
    local x, y, w, h = frame:GetRect()
    local scale = frame:GetEffectiveScale() / UIParent.scale
    return x * scale, y * scale, (x + w) * scale, (y + h) * scale
end

local function onScreen(frame)
    local l, b, r, t = edges(frame)
    assert(l >= 0 and b >= 0 and r <= UIParent.width and t <= UIParent.height, "prompt extends offscreen")
    return l, b, r, t
end

local history = region(20, 24, 260, 76)
history.name = "ChatFrame1"
ChatFrame1Tab = region(20, 103, 60, 32)
local box = region(20, 2, 280, 16)
box.chatFrame, box.text = history, "Check the draft"
function box:GetText() return self.text end

local function checkReview()
    local prompt = assert(visible(), "missing Send/Back")
    local text = prompt.label.text
    assert(text:find("buttona%-normal.-Send") and text:find("buttonb%-normal.-Back"))
    local l, b, r, t = onScreen(prompt)
    for _, frame in ipairs({ history, box }) do
        local left, bottom, right, top = edges(frame)
        assert(r + 6 <= left or l >= right + 6 or t + 6 <= bottom or b >= top + 6,
            frame == history and "Send/Back overlaps chat history" or "Send/Back overlaps the editor")
    end
    return l, b, r, t
end

gamepad = true
voice.showReview(box)
assert(not visible())
focus = box
voice.showReview(box)
local l, b, r = checkReview()
assert(b >= 141 and (l + r) / 2 == 150, "leave room for the chat tabs")
ChatFrame1Tab.height = 48
l, b = checkReview()
assert(b >= 157, "follow the tab height without moving the chat frame")
ChatFrame1Tab.hidden = true
local legend = region(20, -32, 240, 32)
history.FloatingChatFrameinputLegend = legend
checkReview()
legend.bottom = 0
checkReview()
history.bottom, box.bottom = 164, 142
legend.bottom = 110.0001
assert(not visible(), "do not duplicate WoW's fully visible Send and Back row")
legend.hidden = true
checkReview()
legend.hidden, legend.transparent = false, true
checkReview()
legend.transparent, legend.left = false, -20
checkReview()
history.FloatingChatFrameinputLegend = nil
history.left, history.bottom, history.scale = 260, 90, 1.2
box.left, box.bottom, box.scale = 390, 280, 0.8
l, b, r = checkReview()
assert(b > 296 and math.abs((l + r) / 2 - 585) < 0.01, "follow a moved, scaled chat with the editor on top")
history.bottom, box.bottom = 230, 300
local _, _, _, top = checkReview()
assert(top < 300, "near the top edge, place the prompt below chat")

UIParent.width = 320
history = region(0, 30, 230, 456)
box = region(0, 0, 230, 24)
box.chatFrame, box.text = history, "Narrow layout"
function box:GetText() return self.text end
focus = box
voice.showReview(box)
assert(checkReview() > 230, "use the narrow space beside chat")
box.width = 320
assert(checkReview() > 230, "move up the side to clear a wider editor")
history.width = 320
assert(not visible(), "never clamp the prompt over chat when there is no room")
history.height = 210
checkReview()
history.left = nil
assert(not visible(), "wait for the chat frame to finish layout")
history.left = 90
checkReview()

focus = nil
assert(not visible())
focus = box
assert(not visible(), "refocusing must not revive a stale draft prompt")
voice.showReview(box)
box.text = ""
assert(not visible())
voice.showReview(box)
assert(not visible())
box.text = "Another draft"
voice.showReview(box)
box.hidden = true
assert(not visible())
box.hidden = false
voice.showReview(box)
voice.showReview(nil)
assert(not visible())
gamepad = false
voice.showReview(box)
assert(not visible())

UIParent.width = 864
local lbX = { shoulder = "PADLSHOULDER", face = "PAD3", label = "LB + X" }
local rbY = { shoulder = "PADRSHOULDER", face = "PAD4", label = "RB + Y" }
local rbB = { shoulder = "PADRSHOULDER", face = "PAD2", label = "RB + B" }
local function wing(x, y)
    local bar = region(x, y, 160, 90)
    bar.actionButtons = {}
    for i = 5, 7 do bar.actionButtons[i] = region(x + (i - 5) * 32, y, 30, 30) end
    return bar
end
local friendly, hostile = wing(140, 100), wing(540, 60)
local function checkWing(preset, slot, recordingBar)
    voice.showWing(preset, recordingBar ~= nil)
    local prompt, mic = visible()
    if slot then
        local l, b, r, t = edges(assert(mic, "missing mic on disabled slot"))
        local left, bottom, right, top = edges(slot)
        local difference = math.abs(l - left) + math.abs(b - bottom) + math.abs(r - right) + math.abs(t - top)
        assert(difference < 0.01, "mic must fit the current disabled slot")
    else
        assert(not mic, "the mic must not cover a live action")
    end
    if recordingBar then
        assert(prompt and prompt.label.text:find("Listening"))
        local l, b, r = onScreen(prompt)
        local left, _, right, top = edges(recordingBar)
        assert(b > top and math.abs(l + r - left - right) < 0.01, "Listening must follow the active wing")
    else
        assert(not prompt, "no idle text on the wing")
    end
end
assert(voice.shortcutLabel(lbX):find("LShoulder_64.-buttonx%-normal"))
assert(voice.shortcutLabel(rbY):find("RShoulder_64.-buttony%-normal"))
assert(voice.shortcutLabel(rbB):find("RShoulder_64.-buttonb%-normal"))
assert(voice.shortcutLabel({ label = "Off" }) == "Off")
checkWing(lbX)
gamepad = true
checkWing(lbX)
GamepadMainActionBarFrame = { PageUnit = { actionBars = {
    friendlyTargetingBar = friendly, hostileTargetingBar = hostile,
} } }
local x = friendly.actionButtons[5]
checkWing(lbX, x)
checkWing(lbX, x, friendly)
friendly.left, friendly.bottom, friendly.scale = 210, 160, 1.2
x.left, x.bottom, x.scale = 210, 160, 1.2
checkWing(lbX, x, friendly)
x.enabled = true
checkWing(lbX, nil, friendly)
x.bottom = 252
checkWing(lbX, nil, friendly)
local _, listeningBottom = edges(visible())
local _, _, _, actionTop = edges(x)
assert(listeningBottom > actionTop, "Listening must clear actions above the bar")
x.enabled, x.hidden = false, true
checkWing(lbX)
x.hidden, x.transparent = false, true
checkWing(lbX)
checkWing(rbY, hostile.actionButtons[6])
checkWing(rbB, hostile.actionButtons[7])
swapped = true
checkWing(rbY, friendly.actionButtons[6], friendly)
checkWing(lbX, hostile.actionButtons[5], hostile)
hostile.bottom = UIParent.height - hostile.height
voice.showWing(lbX, true)
local prompt, mic = visible()
assert(not prompt and mic, "never clamp Listening onto the wing")
hostile.hidden = true
voice.showWing(lbX, true)
prompt, mic = visible()
assert(not prompt and not mic, "a hidden wing must hide both overlays")
checkWing({ face = "PAD3", label = "X alone" })
checkWing(nil)
print("Respec Voice controller prompts passed")
