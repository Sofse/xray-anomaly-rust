-- UIWindow_script.cpp and xrCore/_color.h return a signed int. LuaJIT bit
-- operations already produce that representation, including negative colors.
local band, bor, shl, shr = bit.band, bit.bor, bit.lshift, bit.rshift
local function packed(value, shift)
    return shl(band(math.modf(value), 255), shift)
end
function GetARGB(a,r,g,b)
    return bor(packed(a,24),packed(r,16),packed(g,8),packed(b,0))
end
for channel,shift in pairs({A=24,R=16,G=8,B=0}) do
    local mask = bit.bnot(shl(255,shift))
    _G["ClrGet"..channel] = function(color) return band(shr(color,shift),255) end
    _G["ClrSet"..channel] = function(color,value)
        return bor(band(color,mask),packed(value,shift))
    end
end

-- References between Lua objects stay in the VM. Native Luabind objects own
-- coordinates and flags. Only dialogs in the holder are rooted across frames.
local graph = setmetatable({}, {__mode="k"})
local function state(w)
    local n = graph[w]
    if not n then
        n = {children={}, callbacks={}, links=setmetatable({}, {__mode="v"}), cursor=true, center=true}
        graph[w] = n
    end
    return n
end

local function attach(parent, child)
    assert(parent and child and not state(child).links.parent, "child already attached")
    local node = parent
    while node do
        assert(not rawequal(node,child), "cyclic UI hierarchy")
        node = state(node).links.parent
    end
    table.insert(state(parent).children, child)
    state(child).links.parent = parent
end

local function detach(parent, child)
    local children = state(parent).children
    for i, current in ipairs(children) do
        if rawequal(current,child) then
            table.remove(children, i)
            state(current).links.parent = nil
            return
        end
    end
end

local function find(w, name)
    if w:WindowName() == name then return w end
    for _, child in ipairs(state(w).children) do
        local found = find(child, name)
        if found then return found end
    end
end

local function update(w)
    for _,child in ipairs(state(w).children) do
        if child:IsShown() then child:Update() end
    end
end

local ui_cursor_x, ui_cursor_y = 0, 0
function GetCursorPosition()
    return vector2():set(ui_cursor_x, ui_cursor_y)
end
local abs_rect_xy
-- Luabind copies base methods when the subclass is declared.
for _,class in ipairs({CUIWindow,CUIStatic,CUIButton,CUI3tButton,CUICheckButton,CUIEditBox,CUIComboBox,CUITextWnd,CUIFrameWindow,CUIProgressBar,CUIDialogWnd,CUIMessageBoxEx,CUIScriptWnd,CUIScrollView,CUIListBox,CUIListBoxItem,CUIMMShniaga}) do
    class.AttachChild = attach
    class.AttachChildKeepOwner = attach
    class.DetachChild = detach
    class.FindChild = find
    class.SetWindowName = function(w,name) state(w).name = name end
    class.WindowName = function(w) return state(w).name or "" end
    class.Update = update
    class.GetAbsoluteRect = function(w, rect)
        local x, y = abs_rect_xy(w)
        rect:set(x, y, x + w:GetWidth(), y + w:GetHeight())
        return rect
    end
    class.IsCursorOverWindow = function(w)
        if not w:IsShown() then return false end
        local x, y = abs_rect_xy(w)
        return ui_cursor_x >= x and ui_cursor_x <= x + w:GetWidth()
            and ui_cursor_y >= y and ui_cursor_y <= y + w:GetHeight()
    end
end

-- XML statics use native window geometry and ownership through the dialog tree.
local function set_text(widget, text)
    local visual = state(widget)
    visual.text = visual.text or {font="medium", align="l", color=-1}
    visual.text.value = text
end

function CUIStatic:TextControl() return self end
CUIStatic.SetText = set_text
function CUIStatic:SetTextST(text) set_text(self, game.translate_string(text)) end
function CUIStatic:SetTextColor(color)
    local visual = state(self)
    visual.text = visual.text or {font="medium", align="l"}
    visual.text.color = color
end
function CUIStatic:InitTexture(name)
    local visual = state(self)
    visual.texture = {
        name=name or "",
        source={0, 0, 0, 0},
        color=GetARGB(255, 255, 255, 255),
        stretch=visual.texture and visual.texture.stretch or false,
        x=0,
        y=0,
    }
end
function CUIStatic:SetTextureColor(color)
    local visual = state(self)
    visual.texture = visual.texture or {name="", source={0, 0, 0, 0}, stretch=false, x=0, y=0}
    visual.texture.color = color
end
function CUIStatic:SetStretchTexture(enable)
    local visual = state(self)
    visual.texture = visual.texture or {name="", source={0, 0, 0, 0}, color=GetARGB(255, 255, 255, 255), x=0, y=0}
    visual.texture.stretch = enable and true or false
end
function CUIStatic:SetTextureRect(rect)
    local visual = state(self)
    visual.texture = visual.texture or {name="", color=GetARGB(255, 255, 255, 255), stretch=false, x=0, y=0}
    visual.texture.source = {rect.x1, rect.y1, rect.x2 - rect.x1, rect.y2 - rect.y1}
end
function CUIStatic:GetTextureRect()
    local tex = state(self).texture
    local s = tex and tex.source or {0, 0, 0, 0}
    return Frect():set(s[1], s[2], s[1] + s[3], s[2] + s[4])
end
function CUIStatic:AdjustHeightToText()
    local t = state(self).text
    if not t then return end
    local w = math.max(self:GetWidth(), 16)
    local lines = 1
    for _ in string.gmatch(t.value or "", "\n") do lines = lines + 1 end
    local approx = math.max(lines, math.ceil(#(t.value or "") * 6 / w))
    self:SetWndSize(vector2():set(self:GetWidth(), math.max(self:GetHeight(), approx * 14)))
end
function CUIStatic:AdjustWidthToText()
    local t = state(self).text
    if not t then return end
    self:SetWndSize(vector2():set(math.max(self:GetWidth(), #(t.value or "") * 7), self:GetHeight()))
end
function CUIStatic:SetEllipsis(enable)
    state(self).ellipsis = enable and true or false
end
function CUIStatic:SetTextComplexMode(enable)
    state(self).complex_mode = enable and true or false
end
function CUIStatic:SetVTextAlignment(align)
    local visual = state(self)
    visual.text = visual.text or {font="medium", align="l"}
    visual.text.valign = align
end
function CUIStatic:SetTextAlignment(alignment)
    local alignments = {[0]="l", [1]="r", [2]="c"}
    local visual = state(self)
    visual.text = visual.text or {font="medium", align="l"}
    visual.text.align = alignments[alignment] or "l"
end
function CUIStatic:GetText()
    local t = state(self).text
    return t and t.value or ""
end
function CUIStatic:SetHeading(angle)
    state(self).heading = angle or 0
end
function CUIStatic:GetHeading()
    return state(self).heading or 0
end
function CUIStatic:EnableHeading(enable)
    state(self).heading_enabled = enable and true or false
end
function CUIStatic:SetHeadingPivot(pivot, pos, fixed)
    state(self).heading_pivot = {pivot, pos, fixed}
end
function CUIStatic:SetConstHeading(enable)
    state(self).const_heading = enable and true or false
end
function CUIStatic:GetTextureName()
    local t = state(self).texture
    return t and t.name or ""
end
function CUIStatic:GetTextureColor()
    local t = state(self).texture
    return t and t.color or -1
end
function CUIStatic:SetTextPos(x, y)
    state(self).text_offset = {x or 0, y or 0}
end
function CUIStatic:SetWndRect(rect)
    self:SetWndPos(vector2():set(rect.x1, rect.y1))
    self:SetWndSize(vector2():set(rect.x2 - rect.x1, rect.y2 - rect.y1))
end
function CUIStatic:GetWndSize()
    return vector2():set(self:GetWidth(), self:GetHeight())
end
function CUIWindow:GetWndSize()
    return vector2():set(self:GetWidth(), self:GetHeight())
end
function CUIWindow:SetWndRect(rect)
    self:SetWndPos(vector2():set(rect.x1, rect.y1))
    self:SetWndSize(vector2():set(rect.x2 - rect.x1, rect.y2 - rect.y1))
end
function CUIWindow:SetHeading(angle) CUIStatic.SetHeading(self, angle) end
function CUIWindow:GetHeading() return CUIStatic.GetHeading(self) end
function CUIWindow:EnableHeading(enable) CUIStatic.EnableHeading(self, enable) end
function CUITextWnd:AdjustHeightToText() CUIStatic.AdjustHeightToText(self) end
function CUITextWnd:AdjustWidthToText() CUIStatic.AdjustWidthToText(self) end
function CUITextWnd:SetEllipsis(enable) CUIStatic.SetEllipsis(self, enable) end
function CUITextWnd:SetTextComplexMode(enable) CUIStatic.SetTextComplexMode(self, enable) end
function CUITextWnd:SetVTextAlignment(align) CUIStatic.SetVTextAlignment(self, align) end
function CUITextWnd:GetText() return CUIStatic.GetText(self) end
function CUIWindow:SetTextureRect(rect) CUIStatic.SetTextureRect(self, rect) end
function CUIWindow:SetTextureColor(color) CUIStatic.SetTextureColor(self, color) end
function CUIWindow:InitTexture(name) CUIStatic.InitTexture(self, name) end
function CUIWindow:SetStretchTexture(enable) CUIStatic.SetStretchTexture(self, enable) end

-- Real `relation_registry` backed by stock `creatures/game_relations.ltx` (`[communities_relations]`).
relation_registry = relation_registry or {}
do
    local rel_cache = nil
    local function ensure_relations()
        if rel_cache then return rel_cache end
        rel_cache = {order={}, index={}, matrix={}}
        local ok, ini = pcall(function() return ini_file("creatures\\game_relations.ltx") end)
        if not ok or not ini or not ini:section_exist("game_relations") then
            return rel_cache
        end
        local list = ini:r_string("game_relations", "communities")
        local tokens = {}
        for tok in string.gmatch(list or "", "[^,%s]+") do
            table.insert(tokens, tok)
        end
        for i = 1, #tokens, 2 do
            local name = tokens[i]
            local idx = tonumber(tokens[i + 1])
            if name and idx ~= nil then
                rel_cache.order[idx + 1] = name
                rel_cache.index[name] = idx
            end
        end
        for _, row_name in ipairs(rel_cache.order) do
            if ini:line_exist("communities_relations", row_name) then
                local row = {}
                local line = ini:r_string("communities_relations", row_name)
                local col = 1
                for num in string.gmatch(line or "", "[^,%s]+") do
                    row[rel_cache.order[col] or col] = tonumber(num) or 0
                    col = col + 1
                end
                rel_cache.matrix[row_name] = row
            end
        end
        return rel_cache
    end
    function relation_registry.community_relation(from_comm, to_comm)
        local data = ensure_relations()
        local row = data.matrix[from_comm]
        if row and row[to_comm] ~= nil then return row[to_comm] end
        return 0
    end
    function relation_registry.set_community_relation(from_comm, to_comm, value)
        local data = ensure_relations()
        data.matrix[from_comm] = data.matrix[from_comm] or {}
        data.matrix[from_comm][to_comm] = value
    end
end
for _,class in ipairs({CUIButton,CUI3tButton}) do
    class.TextControl = function(w) return w end
    class.SetTextST = function(w,text) set_text(w, game.translate_string(text)) end
    class.SetTextColor = CUIStatic.SetTextColor
end
CUITextWnd.SetText = set_text
CUIButton.SetText = set_text
CUI3tButton.SetText = set_text
function CUITextWnd:SetTextST(text) set_text(self, game.translate_string(text)) end
function CUITextWnd:SetTextColor(color)
    local visual = state(self)
    visual.text = visual.text or {font="medium", align="l"}
    visual.text.color = color
end
function CUITextWnd:SetTextAlignment(alignment)
    local alignments = {[0]="l", [1]="r", [2]="c"}
    assert(alignments[alignment], "invalid CUITextWnd alignment")
    local visual = state(self)
    visual.text = visual.text or {font="medium", align="l"}
    visual.text.align = alignments[alignment]
end
function CUIFrameWindow:SetColor(color)
    local texture = state(self).texture
    if texture then texture.color = color end
end

local function xml_attribute(xml, path, index, key, suffix)
    return xml:ReadAttribute(path..(suffix or ""), index, key)
end

local function xml_number(xml, path, index, key, suffix, default)
    return tonumber(xml_attribute(xml, path, index, key, suffix)) or default or 0
end

local function xml_color(xml, path, index, suffix)
    return GetARGB(
        xml_number(xml, path, index, "a", suffix, 255),
        xml_number(xml, path, index, "r", suffix, 255),
        xml_number(xml, path, index, "g", suffix, 255),
        xml_number(xml, path, index, "b", suffix, 255)
    )
end

local init_static_xml

local function init_window_xml(widget, xml, path, index)
    assert(xml:NodeExist(path, index), "XML window node missing: "..path)
    widget:SetWndPos(vector2():set(xml_number(xml, path, index, "x"), xml_number(xml, path, index, "y")))
    widget:SetWndSize(vector2():set(xml_number(xml, path, index, "width"), xml_number(xml, path, index, "height")))
    local wname = xml:ReadValue(path..":window_name", index)
    if wname ~= "" then
        widget:SetWindowName(wname)
    end
    local visual = state(widget)
    visual.centered = xml_attribute(xml, path, index, "alignment"):find("c", 1, true) ~= nil

    local count = xml:GetNodesNum(path, index, "auto_static")
    if count > 0 then
        assert(xml:NavigateToNode(path, index))
        local ok, err = pcall(function()
            for ordinal = 0, count - 1 do
                local child = CUIStatic()
                init_static_xml(child, xml, "auto_static", ordinal)
                child:SetWindowName("auto_static_"..ordinal)
                child:SetAutoDelete(true)
                widget:AttachChild(child)
            end
        end)
        xml:_leave_node()
        if not ok then error(err, 0) end
    end
end

init_static_xml = function(widget, xml, path, index)
    assert(xml:NodeExist(path, index), "XML static node missing: "..path)
    init_window_xml(widget, xml, path, index)
    local visual = state(widget)

    local texture = xml:ReadValue(path..":texture", index)
    if texture ~= "" then
        local source = {
            xml_number(xml, path, index, "x", ":texture"),
            xml_number(xml, path, index, "y", ":texture"),
            xml_number(xml, path, index, "width", ":texture"),
            xml_number(xml, path, index, "height", ":texture"),
        }
        visual.texture = {
            name=texture, source=source, color=xml_color(xml, path, index, ":texture"),
            stretch=xml_number(xml, path, index, "stretch") ~= 0,
            x=xml_number(xml, path, index, "x", ":texture_offset"),
            y=xml_number(xml, path, index, "y", ":texture_offset"),
        }
    end
    if xml:NodeExist(path..":text", index) then
        local font = xml_attribute(xml, path, index, "font", ":text")
        local raw = xml:ReadValue(path..":text", index)
        visual.text = {
            value=raw ~= "" and game.translate_string(raw) or "",
            font=font~="" and font or "medium",
            align=xml_attribute(xml, path, index, "align", ":text"),
            color=xml_color(xml, path, index, ":text"),
        }
    end
end

local function build_static(xml, path, index)
    local widget = CUIStatic()
    init_static_xml(widget, xml, path, index)
    return widget
end

local function scroll_state(view)
    local st = state(view)
    if not st.scroll then
        local pad = CUIWindow()
        pad:SetAutoDelete(true)
        view:AttachChild(pad)
        st.scroll = {
            pad = pad,
            right_indent = 0,
            left_indent = 0,
            up_indent = 0,
            down_indent = 0,
            vert_interval = 0,
            fixed_scrollbar = true,
            scrollbar_width = 16,
            need_recalc = false,
            vert_flip = false,
            inverse_dir = false,
            scroll_pos = 0,
        }
    end
    return st.scroll
end

local function need_show_scrollbar(view, sc)
    return sc.fixed_scrollbar or view:GetHeight() < sc.pad:GetHeight()
end

local function recalc_scroll(view)
    local sc = scroll_state(view)
    local children = state(sc.pad).children
    local item_x = sc.right_indent
    local item_y = sc.vert_interval + sc.up_indent
    local pad_w = 0
    local pad_h = sc.up_indent + sc.down_indent
    local start_i, end_i, step = 1, #children, 1
    if sc.vert_flip then
        start_i, end_i, step = #children, 1, -1
    end
    for i = start_i, end_i, step do
        local child = children[i]
        child:SetWndPos(vector2():set(item_x, item_y))
        local cw, ch = child:GetWidth(), child:GetHeight()
        item_y = item_y + ch + sc.vert_interval
        pad_h = pad_h + ch + sc.vert_interval
        if cw > pad_w then pad_w = cw end
    end
    sc.pad:SetWndSize(vector2():set(pad_w, pad_h))
    if sc.inverse_dir then
        local p = sc.pad:GetWndPos()
        sc.pad:SetWndPos(vector2():set(p.x, view:GetHeight() - pad_h))
    end
    sc.need_recalc = false
end

function CUIScrollView:AddWindow(child, auto_delete)
    local sc = scroll_state(self)
    if auto_delete then child:SetAutoDelete(true) end
    sc.pad:AttachChild(child)
    sc.need_recalc = true
end

function CUIScrollView:RemoveWindow(child)
    local sc = scroll_state(self)
    sc.pad:DetachChild(child)
    sc.need_recalc = true
end

function CUIScrollView:Clear()
    local sc = scroll_state(self)
    local children = state(sc.pad).children
    for i = #children, 1, -1 do
        local child = children[i]
        table.remove(children, i)
        state(child).links.parent = nil
    end
    sc.need_recalc = true
    self:ScrollToBegin()
end

function CUIScrollView:SetFixedScrollBar(b)
    scroll_state(self).fixed_scrollbar = b and true or false
end

function CUIScrollView:GetDesiredChildWidth()
    local sc = scroll_state(self)
    if need_show_scrollbar(self, sc) then
        return self:GetWidth() - sc.scrollbar_width - sc.right_indent - sc.left_indent
    end
    return self:GetWidth() - sc.right_indent - sc.left_indent
end

function CUIScrollView:GetMinScrollPos() return 0 end

function CUIScrollView:GetMaxScrollPos()
    local sc = scroll_state(self)
    if sc.need_recalc then recalc_scroll(self) end
    local vh = self:GetHeight()
    if vh <= 0 then return 0 end
    return math.floor(sc.pad:GetHeight() * ((vh + sc.up_indent + sc.down_indent) / vh))
end

function CUIScrollView:GetCurrentScrollPos()
    return scroll_state(self).scroll_pos
end

function CUIScrollView:SetScrollPos(value)
    local sc = scroll_state(self)
    if sc.need_recalc then recalc_scroll(self) end
    local max_pos = self:GetMaxScrollPos()
    if value < 0 then value = 0 end
    if value > max_pos then value = max_pos end
    sc.scroll_pos = value
    local p = sc.pad:GetWndPos()
    sc.pad:SetWndPos(vector2():set(p.x, -value))
end

function CUIScrollView:ScrollToBegin()
    self:SetScrollPos(0)
end

function CUIScrollView:ScrollToEnd()
    self:SetScrollPos(self:GetMaxScrollPos())
end

function CUIScrollView:Update()
    local sc = scroll_state(self)
    if sc.need_recalc then recalc_scroll(self) end
    update(self)
end

local function init_scroll_view(view, xml, path, index)
    init_window_xml(view, xml, path, index)
    local sc = scroll_state(view)
    sc.pad:SetWndPos(vector2():set(0, 0))
    sc.right_indent = xml_number(xml, path, index, "right_ident")
    sc.left_indent = xml_number(xml, path, index, "left_ident")
    sc.up_indent = xml_number(xml, path, index, "top_indent")
    sc.down_indent = xml_number(xml, path, index, "bottom_indent")
    sc.vert_interval = xml_number(xml, path, index, "vert_interval")
    sc.inverse_dir = xml_number(xml, path, index, "inverse_dir") == 1
    sc.vert_flip = xml_number(xml, path, index, "flip_vert") == 1
    local always = xml_attribute(xml, path, index, "always_show_scroll")
    sc.fixed_scrollbar = always == "" or tonumber(always) == 1
    sc.need_recalc = true
end

function CScriptXmlInit:InitStatic(path,parent)
    local widget = build_static(self,path,0)
    if parent then parent:AttachChild(widget) end
    return widget
end
-- CUIProgressBar mirroring src/xrGame/ui/UIProgressBar.cpp
local function progress_state(w)
    local st = state(w)
    if not st.progress then
        st.progress = {pos=0, min=0, max=1, horizontal=true, color=GetARGB(255, 255, 255, 255)}
    end
    return st.progress
end
function CUIProgressBar:SetRange(min_v, max_v)
    local p = progress_state(self)
    p.min = min_v or 0
    p.max = max_v or 1
end
function CUIProgressBar:SetProgressPos(pos)
    local p = progress_state(self)
    if pos < p.min then pos = p.min end
    if pos > p.max then pos = p.max end
    p.pos = pos
end
function CUIProgressBar:GetProgressPos() return progress_state(self).pos end
function CUIProgressBar:GetRange_min() return progress_state(self).min end
function CUIProgressBar:GetRange_max() return progress_state(self).max end
function CUIProgressBar:ShowBackground(enable) progress_state(self).show_bg = enable and true or false end
function CUIProgressBar:ForceSetProgressPos(pos) self:SetProgressPos(pos) end
function CUIProgressBar:SetColor(color) progress_state(self).color = color end
function CUIProgressBar:SetStretchTexture(enable) CUIStatic.SetStretchTexture(self, enable) end
function CScriptXmlInit:InitProgressBar(path, parent)
    local w = CUIProgressBar()
    init_window_xml(w, self, path, 0)
    local p = progress_state(w)
    p.horizontal = xml_number(self, path, 0, "horz", nil, 1) ~= 0
    p.pos = xml_number(self, path, 0, "pos", nil, 0)
    p.min = xml_number(self, path, 0, "min", nil, 0)
    p.max = xml_number(self, path, 0, "max", nil, 100)
    local tex = self:ReadValue(path..":progress:texture", 0)
    if tex ~= "" then
        state(w).texture = {
            name=tex, source={0, 0, 0, 0},
            color=xml_color(self, path, 0, ":progress:texture"),
            stretch=true, x=0, y=0,
        }
    end
    w:SetAutoDelete(true)
    if parent then parent:AttachChild(w) end
    return w
end
-- Combo box state is owned by the UI tree, like other Lua-managed widgets.
local function combo_state(w)
    local st = state(w)
    if not st.combo then st.combo = {items={}, selected=nil, id=0, disabled={}, open=false, length=4, offset=0, scroll=true} end
    return st.combo
end
function CUIComboBox:SetListLength(n) combo_state(self).length = math.max(1, n) end
function CUIComboBox:SetVertScroll(v) combo_state(self).scroll = v ~= false end
function CUIComboBox:AddItem(text,id)
    local c = combo_state(self)
    table.insert(c.items, {text=text,id=id})
end
function CUIComboBox:GetText() return (state(self).text or {}).value or "" end
function CUIComboBox:SetText(text) set_text(self,text) end
function CUIComboBox:GetTextOf(index) local item=combo_state(self).items[index+1]; return item and item.text or "" end
function CUIComboBox:CurrentID() return combo_state(self).id end
function CUIComboBox:SetCurrentIdx(index) combo_state(self).selected = index end
function CUIComboBox:GetCurrentIdx() return combo_state(self).selected or 4294967295 end
function CUIComboBox:disable_id(id) combo_state(self).disabled[id] = true end
function CUIComboBox:enable_id(id) combo_state(self).disabled[id] = nil end
function CUIComboBox:ClearList()
    local c=combo_state(self); c.items={}; c.selected=nil; c.id=0; c.open=false; c.disabled={}; c.offset=0; self:SetText("")
end
function CScriptXmlInit:InitComboBox(path,parent)
    local w=CUIComboBox()
    init_window_xml(w,self,path,0)
    w:SetWndSize(vector2():set(w:GetWidth(),20))
    local c=combo_state(w)
    c.length=math.max(1,xml_number(self,path,0,"list_length",nil,4))
    c.scroll=xml_number(self,path,0,"always_show_scroll",nil,1)==1
    state(w).texture={name="ui_inGame2_combobox_linetext",source={0,0,0,0},color=-1,stretch=true,x=0,y=0}
    state(w).text={value="",font="medium",align="l",color=GetARGB(255,0,255,0)}
    if parent then w:SetAutoDelete(true); parent:AttachChild(w) end
    return w
end

function CScriptXmlInit:InitScrollView(path,parent)
    assert(self:GetNodesNum(path, 0, "text") == 0,
        "XML scroll view text children are not supported: "..path)
    local widget = CUIScrollView()
    init_scroll_view(widget, self, path, 0)
    if parent then
        widget:SetAutoDelete(true)
        if parent:cast_ScrollView() then
            parent:AddWindow(widget, true)
        else
            parent:AttachChild(widget)
        end
    end
    return widget
end
function CScriptXmlInit:InitFrame(path,parent)
    local widget = CUIFrameWindow()
    init_static_xml(widget,self,path,0)
    if parent then
        widget:SetAutoDelete(true)
        parent:AttachChild(widget)
    end
    return widget
end
function CScriptXmlInit:InitTextWnd(path,parent)
    local widget = CUITextWnd()
    init_static_xml(widget,self,path,0)
    if parent then
        widget:SetAutoDelete(true)
        parent:AttachChild(widget)
    end
    return widget
end

local edit_focus = setmetatable({}, {__mode="v"})
local function edit_state(w)
    local s = state(w)
    if not s.edit then
        s.edit = {value="", cursor=0, anchor=0, limit=255, read_only=false,
                  number_only=false, file_name=false, password=false, keys={}}
    end
    return s.edit
end
local function edit_display(w)
    local e = edit_state(w)
    local _, characters = e.value:gsub("[^\128-\191]", "")
    set_text(w, e.password and string.rep("*", characters) or e.value)
end
function CUIEditBox:SetText(value)
    local e = edit_state(self)
    value = tostring(value or "")
    if #value > e.limit then
        local cut = e.limit
        while cut > 0 and value:byte(cut + 1) >= 128 and value:byte(cut + 1) < 192 do
            cut = cut - 1
        end
        value = value:sub(1, cut)
    end
    e.value, e.cursor, e.anchor = value, #value, #value
    edit_display(self)
end
function CUIEditBox:GetText() return edit_state(self).value end
function CUIEditBox:CaptureFocus(capture)
    if capture then
        local previous = edit_focus[1]
        if previous and not rawequal(previous, self) then edit_state(previous).keys = {} end
        edit_focus[1] = self
    elseif rawequal(edit_focus[1], self) then
        edit_focus[1] = nil
        edit_state(self).keys = {}
    end
end
function CUIEditBox:SetNextFocusCapturer(next) edit_state(self).next_focus = next end

function CScriptXmlInit:InitEditBox(path,parent)
    local w = CUIEditBox()
    init_static_xml(w, self, path, 0)
    local e = edit_state(w)
    local count = xml_number(self, path, 0, "max_symb_count")
    e.number_only = xml_number(self, path, 0, "num_only") == 1
    e.read_only = xml_number(self, path, 0, "read_only") == 1
    e.file_name = xml_number(self, path, 0, "file_name_mode") == 1
    e.password = xml_number(self, path, 0, "password") ~= 0
    if count > 0 or e.number_only or e.read_only or e.file_name then
        e.limit = math.max(8, math.min(4096, count > 0 and count or 32)) - 1
    end
    if self:NodeExist(path..":text_color:e", 0) then
        state(w).text = state(w).text or {font="medium", align="l"}
        state(w).text.color = xml_color(self, path, 0, ":text_color:e")
    end
    w:SetText("")
    if parent then
        w:SetAutoDelete(true)
        if parent:cast_ScrollView() then parent:AddWindow(w, true) else parent:AttachChild(w) end
    end
    return w
end

local function init_3t_button(self, path, parent, w, default_base)
    assert(xml_number(self, path, 0, "frame_mode") ~= 1,
        "frame-line 3t buttons are not supported: "..path)
    assert(self:ReadValue(path..":sound_h", 0) == "" and self:ReadValue(path..":sound_t", 0) == "",
        "3t button sounds are not supported: "..path)
    assert(self:ReadAttribute(path, 0, "hint") == "", "3t button hints are not supported: "..path)
    init_static_xml(w, self, path, 0)
    local visual = state(w)
    local b = {textures={}, colors={e=-1,d=GetARGB(255,170,170,170)}, pressed=false, hover=false, accelerators={}}
    local base = self:ReadValue(path..":texture", 0)
    if base == "" and default_base then base = default_base end
    for _, suffix in ipairs({"e", "d", "t", "h"}) do
        local texture = base ~= "" and base.."_"..suffix or self:ReadValue(path..":texture_"..suffix, 0)
        if texture ~= "" then b.textures[suffix] = texture end
        if self:NodeExist(path..":text_color:"..suffix, 0) then
            local sub = ":text_color:"..suffix
            assert(xml_attribute(self,path,0,"color",sub) == "", "named 3t text colors are not supported: "..path)
            b.colors[suffix] = GetARGB(xml_number(self,path,0,"a",sub,255),
                xml_number(self,path,0,"r",sub,0), xml_number(self,path,0,"g",sub,0), xml_number(self,path,0,"b",sub,0))
        end
    end
    for _, attribute in ipairs({"accel", "accel_ext"}) do
        local name = self:ReadAttribute(path, 0, attribute)
        if name ~= "" then
            local key = DIK_keys[name] or DIK_keys["DIK_"..string.upper(name)]
            if not key and string.lower(name:sub(1,1)) == "k" then
                key = DIK_keys["DIK_"..string.upper(name:sub(2))]
            end
            assert(key, "unknown 3t button accelerator: "..name)
            b.accelerators[key] = true
        end
    end
    visual.button = b
    visual.texture = nil
    visual.text = visual.text or {value="", font="medium", align="c", color=-1}
    visual.button_offset = {xml_number(self,path,0,"x",":texture_offset"), xml_number(self,path,0,"y",":texture_offset")}
    if parent then
        w:SetAutoDelete(true)
        if parent:cast_ScrollView() then parent:AddWindow(w, true) else parent:AttachChild(w) end
    end
    return w
end
function CScriptXmlInit:Init3tButton(path, parent)
    return init_3t_button(self, path, parent, CUI3tButton())
end
function CScriptXmlInit:InitCheck(path, parent)
    local w = init_3t_button(self, path, parent, CUICheckButton(), "ui_checker")
    state(w).button.check = false
    return w
end
function CUICheckButton:GetCheck() return state(self).button.check end
function CUICheckButton:SetCheck(value) state(self).button.check = not not value end
function CUICheckButton:SetDependControl(w) state(self).links.dependent = w end
function CUICheckButton:SetVisualState(value)
    if value >= -1 and value <= 3 then state(self).button.manual = value end
end
function CUICheckButton:Update()
    local dependent = state(self).links.dependent
    if dependent then dependent:Enable(self:GetCheck()) end
    update(self)
end

local dialogs = {}
local function show(w,hideIndicators)
    if w:IsShown() then return end
    w:_SetDialogShown(true)
    if w:IsShown() then
        state(w).hideIndicators = hideIndicators
        table.insert(dialogs,w)
    end
end
local function hide(w)
    for i=#dialogs,1,-1 do
        if rawequal(dialogs[i],w) then table.remove(dialogs,i) end
    end
    w:_SetDialogShown(false)
end
for _,class in ipairs({CUIDialogWnd,CUIMessageBoxEx,CUIScriptWnd}) do
    class.ShowDialog = show
    class.HideDialog = hide
    class.AllowMovement = function(w,v) state(w).movement = v end
    class.AllowCursor = function(w,v) state(w).cursor = v end
    class.AllowCenterCursor = function(w,v) state(w).center = v end
    class.AllowWorkInPause = function(w,v) state(w).pause = v end
end
function CUIScriptWnd:Register(child,name)
    if name~=nil then child:SetWindowName(name) end
    state(child).links.target = self
end
-- A weak-key table in LuaJIT can still retain a key through its own value.
-- Do not keep a dialog alive through a callback targeting that same dialog.
local selfTarget = {}
function CUIScriptWnd:AddCallback(name,event,functor,object)
    -- Match C++ CCallbackEx: nil functor silently registers no callback.
    if functor == nil then return end
    assert(type(functor)=="function","AddCallback expects a function")
    local handlers = state(self).callbacks
    handlers[name] = handlers[name] or {}
    handlers[name][event] = {functor,rawequal(object,self) and selfTarget or object}
end
local function send(w,name,event)
    local handlers = state(w).callbacks[name]
    local cb = handlers and handlers[event]
    if not cb then return false end
    cb[1](cb[2]==selfTarget and w or cb[2])
    return true
end
local function route(w,method,...)
    local children = state(w).children
    for i=#children,1,-1 do
        local child=children[i]
        if child:IsEnabled() and child[method] and child[method](child,...) then return true end
    end
    return false
end
function CUIScriptWnd:SendMessage(child, event)
    if not child then return false end
    return send(self, child:WindowName(), event)
end
function CUIScriptWnd:OnKeyboard(key,event) return route(self,"OnKeyboard",key,event) end
function CUIScriptWnd:OnMouse(x,y,event) return route(self,"OnMouse",x,y,event) end
function CUIScriptWnd:OnMouseMoveRelative(dx,dy) route(self,"OnMouseMoveRelative",dx,dy) end

local function top_window(w)
    local node = w
    while state(node).links.parent do
        node = state(node).links.parent
    end
    return node
end

local function is_frozen_by_modal(w)
    local top = dialogs[#dialogs]
    if not top then return false end
    return not rawequal(top, top_window(w))
end

abs_rect_xy = function(w)
    local x, y = 0, 0
    local node = w
    while node do
        local p = node:GetWndPos()
        x = x + p.x
        y = y + p.y
        if state(node).centered then
            x = x - node:GetWidth() * 0.5
            y = y - node:GetHeight() * 0.5
        end
        node = state(node).links.parent
    end
    return x, y
end

local function point_in_widget(w, x, y)
    local wx, wy = abs_rect_xy(w)
    return x >= wx and x <= wx + w:GetWidth() and y >= wy and y <= wy + w:GetHeight()
end

local button_capture = setmetatable({}, {__mode="v"})
local function buttons_at(w, x, y, found)
    if not w:IsShown() or not w:IsEnabled() then return nil end
    local children = state(w).children
    for i = #children, 1, -1 do
        local hit = buttons_at(children[i], x, y, found)
        if hit and not found[1] then found[1] = hit end
    end
    local b = state(w).button
    if b then
        b.hover = w:IsEnabled() and point_in_widget(w, x, y)
        if b.hover and not found[1] then found[1] = w end
    end
    return found[1]
end
local function button_message(w, message)
    local target = state(w).links.target
    if target then return target:SendMessage(w, message) end
end
local function button_key(w, key)
    if not w:IsShown() or not w:IsEnabled() then return false end
    local children = state(w).children
    for i = #children, 1, -1 do if button_key(children[i], key) then return true end end
    local b = state(w).button
    if b and b.accelerators[key] then
        if b.check ~= nil then b.check = not b.check end
        button_message(w, ui_events.BUTTON_CLICKED)
        return true
    end
    return false
end

local function edit_at(w, x, y)
    if not w:IsShown() or not w:IsEnabled() then return nil end
    local children = state(w).children
    for i = #children, 1, -1 do
        local hit = edit_at(children[i], x, y)
        if hit then return hit end
    end
    if state(w).edit and point_in_widget(w, x, y) then return w end
end
local function edit_previous(value, pos)
    if pos <= 0 then return 0 end
    local p = pos
    while p > 1 and value:byte(p) >= 128 and value:byte(p) < 192 do p = p - 1 end
    return p - 1
end
local function edit_next(value, pos)
    local p = pos + 1
    while p < #value and value:byte(p + 1) >= 128 and value:byte(p + 1) < 192 do p = p + 1 end
    return math.min(p, #value)
end
local function edit_replace(w, text)
    local e = edit_state(w)
    if e.read_only then return end
    local a, b = math.min(e.cursor, e.anchor), math.max(e.cursor, e.anchor)
    if #e.value - (b-a) + #text > e.limit then return end
    e.value = e.value:sub(1, a)..text..e.value:sub(b+1)
    e.cursor, e.anchor = a + #text, a + #text
    edit_display(w)
end
local function edit_text(w, text)
    local e = edit_state(w)
    if e.number_only and not text:match("^[%d%+%-%.]+$") then return end
    if e.file_name and text:find('[\\/:*?"<>|%^%%%(%)%[%]]') then return end
    if text:find("[%z\1-\31\127]") then return end
    edit_replace(w, text)
end
local function edit_key(w, key, event)
    local e = edit_state(w)
    local down = event == ui_events.WINDOW_KEY_PRESSED
    if key == 42 or key == 54 or key == 29 or key == 157 then
        e.keys[key] = down
        return true
    end
    if not down then return true end
    local shift = e.keys[42] or e.keys[54]
    local ctrl = e.keys[29] or e.keys[157]
    if ctrl and key == 30 then e.anchor, e.cursor = 0, #e.value; return true end
    if key == 28 or key == 156 then
        w:CaptureFocus(false)
        local target = state(w).links.target
        if target then target:SendMessage(w, ui_events.EDIT_TEXT_COMMIT) end
        return true
    elseif key == 1 then
        if #e.value > 0 and not e.read_only then w:SetText("") else w:CaptureFocus(false) end
        return true
    elseif key == 15 then
        local next = e.next_focus
        if next then w:CaptureFocus(false); next:CaptureFocus(true) end
        return true
    elseif key == 14 or key == 211 then
        if e.cursor == e.anchor then
            if key == 14 then e.anchor = edit_previous(e.value, e.cursor)
            else e.anchor = edit_next(e.value, e.cursor) end
        end
        edit_replace(w, "")
        return true
    elseif key == 203 or key == 205 or key == 199 or key == 207 then
        local pos = e.cursor
        if key == 203 then pos = edit_previous(e.value, pos)
        elseif key == 205 then pos = edit_next(e.value, pos)
        elseif key == 199 then pos = 0 else pos = #e.value end
        e.cursor = pos
        if not shift then e.anchor = pos end
        return true
    end
    return true
end

local message_box_close_events = {
    [ui_events.MESSAGE_BOX_OK_CLICKED] = true,
    [ui_events.MESSAGE_BOX_YES_CLICKED] = true,
    [ui_events.MESSAGE_BOX_QUIT_WIN_CLICKED] = true,
    [ui_events.MESSAGE_BOX_QUIT_GAME_CLICKED] = true,
    [ui_events.MESSAGE_BOX_NO_CLICKED] = true,
    [ui_events.MESSAGE_BOX_CANCEL_CLICKED] = true,
}

local message_box_styles = {
    ok = {"button_ok"},
    info = {},
    direct_ip = {"button_yes", "button_no"},
    ra_login = {"button_yes", "button_no"},
    password = {"button_yes", "button_no"},
    quit_windows = {"button_yes", "button_no"},
    quit_game = {"button_yes", "button_no"},
    yes_no = {"button_yes", "button_no"},
    yes_no_cancel = {"button_yes", "button_no", "button_cancel"},
    yes_no_copy = {"button_yes", "button_no", "button_copy"},
}

local function message_box_child(parent, xml, template, name, required)
    local path = template..":"..name
    if not xml:NodeExist(path, 0) then
        assert(not required, "message box XML child missing: "..path)
        return nil
    end
    local child = CUIStatic()
    init_static_xml(child, xml, path, 0)
    parent:AttachChild(child)
    return child
end

local function message_box_event(box, event)
    local box_state = state(box).message_box
    if not box_state then return false end
    if message_box_close_events[event] then box:HideDialog() end
    local target = state(box).links.target
    if target and target.SendMessage then target:SendMessage(box, event) end
    return true
end

local function message_box_button(box, button_name)
    local box_state = state(box).message_box
    if not box_state or not box_state.buttons[button_name] then return false end
    local event
    if button_name == "button_ok" then
        event = ui_events.MESSAGE_BOX_OK_CLICKED
    elseif button_name == "button_yes" then
        if box_state.style == "quit_windows" then
            event = ui_events.MESSAGE_BOX_QUIT_WIN_CLICKED
        elseif box_state.style == "quit_game" then
            event = ui_events.MESSAGE_BOX_QUIT_GAME_CLICKED
        else
            event = ui_events.MESSAGE_BOX_YES_CLICKED
        end
    elseif button_name == "button_no" then
        event = ui_events.MESSAGE_BOX_NO_CLICKED
    elseif button_name == "button_cancel" then
        event = ui_events.MESSAGE_BOX_CANCEL_CLICKED
    elseif button_name == "button_copy" then
        event = ui_events.MESSAGE_BOX_COPY_CLICKED
    end
    return event and message_box_event(box, event) or false
end

function CUIMessageBoxEx:InitMessageBox(template)
    assert(type(template) == "string" and template ~= "", "InitMessageBox expects a template name")
    local xml = CScriptXmlInit()
    xml:ParseFile("message_box.xml")
    assert(xml:NodeExist(template, 0), "message box XML template missing: "..template)
    local style = xml:ReadAttribute(template, 0, "type")
    assert(style and style ~= "", "message box XML type missing: "..template)
    style = string.lower(style)

    local box_state = state(self)
    if box_state.message_box then
        self:DetachChild(box_state.message_box.root)
    end
    local root = CUIStatic()
    init_static_xml(root, xml, template, 0)
    local root_position = root:GetWndPos()
    self:SetWndRect(Frect():set(
        root_position.x,
        root_position.y,
        root_position.x + root:GetWidth(),
        root_position.y + root:GetHeight()
    ))
    root:SetWndPos(vector2():set(0, 0))
    root:SetWindowName("msg_box")

    -- CUIMessageBox::InitMessageBox attaches the optional picture before text
    -- and buttons, so it participates in the same visibility and draw tree.
    local picture = message_box_child(root, xml, template, "picture", false)
    local text = message_box_child(root, xml, template, "message_text", false)
    local buttons = {}
    local style_buttons = message_box_styles[style] or message_box_styles.ok
    for _, name in ipairs(style_buttons) do
        buttons[name] = message_box_child(root, xml, template, name, true)
    end
    self:AttachChild(root)
    box_state.message_box = {
        root = root,
        picture = picture,
        text = text,
        buttons = buttons,
        style = style,
    }
    self:AllowCenterCursor(false)
end

function CUIMessageBoxEx:SetText(text)
    local box_state = state(self).message_box
    assert(box_state and box_state.text, "message box template has no message_text")
    box_state.text:SetTextST(text)
end

function CUIMessageBoxEx:GetHost()
    return nil
end

function CUIMessageBoxEx:GetPassword()
    return nil
end

function CUIMessageBoxEx:OnKeyboard(key, event)
    if not self:IsShown() or event ~= ui_events.WINDOW_KEY_PRESSED then return false end
    if key == 28 or key == 156 or key == 57 then
        local box_state = state(self).message_box
        if box_state and box_state.style == "info" then
            return message_box_event(self, ui_events.MESSAGE_BOX_OK_CLICKED)
        end
        return message_box_button(self, "button_ok") or message_box_button(self, "button_yes")
    end
    return false
end

function CUIMessageBoxEx:OnMouse(x, y, event)
    if not self:IsShown() or event ~= ui_events.WINDOW_LBUTTON_UP then return false end
    local box_state = state(self).message_box
    if not box_state then return false end
    for name, button in pairs(box_state.buttons) do
        if button:IsShown() and point_in_widget(button, x, y) then
            return message_box_button(self, name)
        end
    end
    return false
end

local function shniaga_state(w)
    local ws = state(w)
    if not ws.shniaga then
        local view = CUIScrollView()
        w:AttachChild(view)
        local shniaga = CUIStatic()
        w:AttachChild(shniaga)
        local magnifier = CUIStatic()
        shniaga:AttachChild(magnifier)
        ws.shniaga = {
            view = view,
            shniaga = shniaga,
            magnifier = magnifier,
            mag_pos = 0,
            offset = 0,
            start_time = 0,
            run_time = 0,
            origin = 0,
            destination = 0,
            moving_stopped = true,
            sound_finalized = false,
            selected_btn = -1,
            page = 3,
            selected = nil,
            buttons = {},
            buttons_new = {},
            buttons_new_network = {},
            sound = nil,
        }
    end
    return ws.shniaga
end

local function page_list(st, page_id)
    if page_id == CUIMMShniaga.epi_main then return st.buttons end
    if page_id == CUIMMShniaga.epi_new_game then return st.buttons_new end
    if page_id == CUIMMShniaga.epi_new_network_game then return st.buttons_new_network end
    return nil
end

local function shniaga_pos(x1, x2, t, run_time)
    local x
    if run_time > 0 and t >= 0 and t <= run_time then
        x = math.log(1 + (t * 10.0) / run_time) / math.log(11.0)
    elseif t <= 0 then
        x = 0
    else
        x = 1
    end
    x = x * math.abs(x2 - x1)
    if x2 - x1 < 0 then
        return x1 - x
    end
    return x1 + x
end

local function select_btn_index(self, btn_idx)
    local st = shniaga_state(self)
    st.view:Update()
    local list = page_list(st, st.page)
    assert(list and btn_idx >= 0 and btn_idx < #list, "button index out of range")
    st.selected = list[btn_idx + 1]
    st.selected_btn = btn_idx
    st.start_time = device():time_continual()
    st.origin = st.shniaga:GetWndPos().y
    st.destination = st.selected:GetWndPos().y - st.magnifier:GetWndPos().y + st.offset
    local h = math.max(self:GetHeight(), 2)
    local run_time = math.floor((math.log(1 + math.abs(st.origin - st.destination)) / math.log(h)) * 300)
    if run_time < 100 then run_time = 100 end
    st.run_time = run_time
    st.sound_finalized = false
    st.moving_stopped = false
end

local function select_btn_window(self, btn)
    local st = shniaga_state(self)
    local list = page_list(st, st.page)
    if not list then return end
    for i, item in ipairs(list) do
        if rawequal(item, btn) then
            select_btn_index(self, i - 1)
            return
        end
    end
end

local function create_shniaga_list(self, list, xml, path)
    for i = #list, 1, -1 do list[i] = nil end
    local st = shniaga_state(self)
    local button_height = tonumber(xml:ReadAttribute("button", 0, "h"))
    assert(button_height and button_height > 0, "Invalid <button h=...> in XML")
    assert(xml:NodeExist(path, 0), "XML menu list missing: "..path)
    local font = xml_attribute(xml, path, 0, "font")
    assert(font ~= "", "Missing font attribute on "..path)
    local color = xml_color(xml, path, 0)
    local count = xml:GetNodesNum(path, 0, "btn")
    local width = st.view:GetDesiredChildWidth()
    assert(xml:NavigateToNode(path, 0))
    local ok, err = pcall(function()
        for i = 0, count - 1 do
            local btn = CUIStatic()
            btn:SetWndPos(vector2():set(0, 0))
            btn:SetWndSize(vector2():set(width, button_height))
            btn:SetWindowName(xml:ReadAttribute("btn", i, "name"))
            local vs = state(btn)
            vs.text = {
                value = game.translate_string(xml:ReadAttribute("btn", i, "caption")),
                font = font,
                align = "c",
                color = color,
            }
            vs.links.target = self
            table.insert(list, btn)
        end
    end)
    xml:_leave_node()
    if not ok then error(err, 0) end
end

local function on_shniaga_btn_click(self)
    local st = shniaga_state(self)
    if not st.selected then return end
    local name = st.selected:WindowName()
    if name == "btn_new_game" then
        self:ShowPage(CUIMMShniaga.epi_new_game)
    elseif name == "btn_new_back" then
        self:ShowPage(CUIMMShniaga.epi_main)
    else
        local target = state(self).links.target or state(self).links.parent
        if target and target.SendMessage then
            target:SendMessage(st.selected, 17)
        end
        st.sound_finalized = true
    end
end

function CUIMMShniaga:SetVisibleMagnifier(f)
    local st = shniaga_state(self)
    local p = st.magnifier:GetWndPos()
    p.x = f and st.mag_pos or 1025
    st.magnifier:SetWndPos(p)
end

function CUIMMShniaga:SetPage(page_id, xml_file, xml_path)
    local st = shniaga_state(self)
    assert(st.page ~= page_id, "cannot replace currently active shniaga page")
    local list = page_list(st, page_id)
    assert(list, "invalid shniaga page_id")
    local tmp = CScriptXmlInit()
    tmp:ParseFile(xml_file)
    create_shniaga_list(self, list, tmp, xml_path)
end

function CUIMMShniaga:ShowPage(page_id)
    local st = shniaga_state(self)
    local list = page_list(st, page_id)
    assert(list, "invalid shniaga page_id")
    st.page = page_id
    st.view:Clear()
    for _, btn in ipairs(list) do
        st.view:AddWindow(btn, false)
    end
    if #list > 0 then
        select_btn_index(self, 0)
    else
        st.selected = nil
        st.selected_btn = -1
    end
end

function CUIMMShniaga:Update()
    local st = shniaga_state(self)
    local now = device():time_continual()
    local elapsed = now - st.start_time
    if now >= st.start_time and elapsed < st.run_time then
        local p = st.shniaga:GetWndPos()
        p.y = shniaga_pos(st.origin, st.destination, elapsed, st.run_time)
        st.shniaga:SetWndPos(p)
    elseif not st.moving_stopped then
        local p = st.shniaga:GetWndPos()
        p.y = st.destination
        st.shniaga:SetWndPos(p)
        st.moving_stopped = true
    end
    if is_frozen_by_modal(self) then return end
    update(self)
end

function CUIMMShniaga:SendMessage(pWnd, msg)
    if msg == 15 then
        select_btn_window(self, pWnd)
    end
end

function CUIMMShniaga:OnMouse(x, y, mouse_action)
    if not self:IsShown() or not self:IsEnabled() or is_frozen_by_modal(self) then
        return false
    end
    local st = shniaga_state(self)
    if mouse_action == 6 then
        local list = page_list(st, st.page)
        if list then
            for i, btn in ipairs(list) do
                if btn:IsShown() and point_in_widget(btn, x, y) then
                    if not rawequal(st.selected, btn) then
                        select_btn_index(self, i - 1)
                    end
                    break
                end
            end
        end
    elseif mouse_action == 0 then
        if st.magnifier:IsShown() and st.selected and point_in_widget(st.magnifier, x, y) then
            on_shniaga_btn_click(self)
            return true
        end
    end
    return route(self, "OnMouse", x, y, mouse_action)
end

function CUIMMShniaga:OnKeyboard(dik, keyboard_action)
    if not self:IsShown() or not self:IsEnabled() or is_frozen_by_modal(self) then
        return false
    end
    local st = shniaga_state(self)
    if keyboard_action == 10 then
        local list = page_list(st, st.page) or {}
        if dik == 200 then
            if st.selected_btn > 0 then select_btn_index(self, st.selected_btn - 1) end
            return true
        elseif dik == 208 then
            if st.selected_btn < #list - 1 then select_btn_index(self, st.selected_btn + 1) end
            return true
        elseif dik == 28 then
            on_shniaga_btn_click(self)
            return true
        elseif dik == 1 then
            if st.page ~= CUIMMShniaga.epi_main then
                self:ShowPage(CUIMMShniaga.epi_main)
            end
            return true
        end
    end
    return route(self, "OnKeyboard", dik, keyboard_action)
end

function CScriptXmlInit:InitMMShniaga(path, parent)
    local widget = CUIMMShniaga()
    local st = shniaga_state(widget)
    init_window_xml(widget, self, path, 0)
    init_static_xml(st.magnifier, self, path..":shniaga:magnifire", 0)
    st.mag_pos = st.magnifier:GetWndPos().x
    init_static_xml(st.shniaga, self, path..":shniaga", 0)
    init_scroll_view(st.view, self, path..":buttons_region", 0)
    st.offset = tonumber(self:ReadValue(path..":shniaga:magnifire:y_offset", 0)) or 0

    create_shniaga_list(widget, st.buttons, self, "menu_main")
    if self:NodeExist("menu_new_game", 0) then
        create_shniaga_list(widget, st.buttons_new, self, "menu_new_game")
    end
    if self:NodeExist("menu_network_game", 0) then
        create_shniaga_list(widget, st.buttons_new_network, self, "menu_network_game")
    end

    if self:NodeExist("menu_sound", 0) then
        local playlist = {}
        local count = self:GetNodesNum("menu_sound", 0, "menu_music")
        if count > 0 and self:NavigateToNode("menu_sound", 0) then
            local ok, err = pcall(function()
                for i = 0, count - 1 do
                    table.insert(playlist, self:ReadValue("menu_music", i))
                end
            end)
            self:_leave_node()
            if not ok then error(err, 0) end
        end
        st.sound = {
            random = xml_number(self, "menu_sound", 0, "random") ~= 0,
            wheel_sound = self:ReadValue("menu_sound:whell_sound", 0),
            wheel_click = self:ReadValue("menu_sound:whell_click", 0),
            playlist = playlist,
        }
    end

    widget:ShowPage(CUIMMShniaga.epi_main)
    if parent then
        widget:SetAutoDelete(true)
        parent:AttachChild(widget)
    end
    return widget
end

local combo_focus = setmetatable({}, {__mode="v"})
local function combo_select(w, index)
    local c=combo_state(w); local item=c.items[index+1]
    if not item or c.disabled[item.id] then return false end
    local changed=c.id~=item.id
    c.selected=index; c.id=item.id; w:SetText(item.text); c.open=false
    c.offset=math.max(0,math.min(index,c.offset,math.max(0,#c.items-c.length)))
    if index >= c.offset+c.length then c.offset=index-c.length+1 end
    local target=state(w).links.target
    if changed and target then target:SendMessage(w,ui_events.LIST_ITEM_SELECT) end
    return true
end

debug.getregistry()["xray.ui.dispatch"] = function(method,paused,...)
    local w=dialogs[#dialogs]
    if not w or not w:IsShown() then return end
    if method=="Update" then
        for _,d in ipairs(dialogs) do if d:IsShown() then d:Update() end end
    elseif w:IsEnabled() and (not paused or state(w).pause) then
        local captured = button_capture[1]
        if captured and (not rawequal(top_window(captured), w) or not captured:IsShown() or not captured:IsEnabled()) then
            state(captured).button.pressed = false
            button_capture[1] = nil
        end
        local focused = edit_focus[1]
        if focused and (not rawequal(top_window(focused), w) or not focused:IsShown() or not focused:IsEnabled()) then
            focused:CaptureFocus(false)
            focused = nil
        end
        if method == "OnMouse" then
            local x, y, event = ...
            ui_cursor_x, ui_cursor_y = x, y
            if event == ui_events.WINDOW_LBUTTON_DOWN then
                local hit = edit_at(w, x, y)
                if focused and not rawequal(focused, hit) then
                    focused:CaptureFocus(false)
                    local target = state(focused).links.target
                    if target then target:SendMessage(focused, ui_events.EDIT_TEXT_COMMIT) end
                end
                if hit then hit:CaptureFocus(true); return true end
            end
            local function combo_hit(node)
                if not node:IsShown() or not node:IsEnabled() then return nil end
                local children=state(node).children
                for i=#children,1,-1 do local hit=combo_hit(children[i]); if hit then return hit end end
                local c=state(node).combo
                if c then
                    local px,py=abs_rect_xy(node)
                    local h=20+(c.open and math.min(c.length,#c.items)*20 or 0)
                    if x>=px and x<=px+node:GetWidth() and y>=py and y<=py+h then return node end
                end
            end
            if event == ui_events.WINDOW_MOUSE_WHEEL_UP or event == ui_events.WINDOW_MOUSE_WHEEL_DOWN then
                local hit=combo_hit(w)
                if hit and combo_state(hit).open then
                    local c=combo_state(hit)
                    local step=event == ui_events.WINDOW_MOUSE_WHEEL_UP and -1 or 1
                    c.offset=math.max(0,math.min(c.offset+step,math.max(0,#c.items-c.length)))
                    return true
                end
            end
            if event == ui_events.WINDOW_LBUTTON_DOWN then
                local hit=combo_hit(w)
                local previous=combo_focus[1]
                if previous and not rawequal(previous,hit) then combo_state(previous).open=false end
                combo_focus[1]=hit
                if hit then
                    local c=combo_state(hit); local _,py=abs_rect_xy(hit)
                    if c.open and y>=py+20 then
                        local px=abs_rect_xy(hit)
                        if c.scroll and #c.items>c.length and x>=px+hit:GetWidth()-16 then
                            local row=math.floor((y-py-20)/20)
                            c.offset=math.floor(row * math.max(0,#c.items-c.length) / math.max(1,c.length-1) + 0.5)
                        else
                            local idx=c.offset+math.floor((y-py-20)/20); local item=c.items[idx+1]
                            if item then combo_select(hit,idx) end
                        end
                    else c.open=not c.open end
                    return true
                end
            end
            local found = {}
            buttons_at(w, x, y, found)
            local hit, captured = found[1], button_capture[1]
            if event == ui_events.WINDOW_LBUTTON_DOWN and hit then
                local check = state(hit).button
                if check.check ~= nil then
                    check.check = not check.check
                    button_message(hit, ui_events.BUTTON_CLICKED)
                    return true
                end
                button_capture[1] = hit
                state(hit).button.pressed = true
                button_message(hit, ui_events.BUTTON_DOWN)
                return true
            elseif event == ui_events.WINDOW_MOUSE_MOVE and captured then
                state(captured).button.pressed = rawequal(captured, hit)
                return true
            elseif event == ui_events.WINDOW_LBUTTON_UP and captured then
                button_capture[1] = nil
                local b = state(captured).button
                local clicked = b.pressed and rawequal(captured, hit) and captured:IsEnabled()
                b.pressed = false
                if clicked then button_message(captured, ui_events.BUTTON_CLICKED) end
                return true
            end
        elseif focused and method == "OnKeyboard" then
            return edit_key(focused, ...)
        elseif focused and method == "OnText" then
            edit_text(focused, (...))
            return true
        elseif method == "OnKeyboard" then
            local key, event = ...
            local combo=combo_focus[1]
            if combo and rawequal(top_window(combo),w) and combo:IsShown() and combo:IsEnabled() and event == ui_events.WINDOW_KEY_PRESSED then
                local c=combo_state(combo)
                if key==1 and c.open then c.open=false; return true end
                if key==28 or key==57 then c.open=not c.open; return true end
                if key==200 or key==208 then
                    local step=key==200 and -1 or 1
                    local idx=c.selected or (step==1 and -1 or #c.items)
                    repeat idx=idx+step until idx<0 or idx>=#c.items or not c.disabled[c.items[idx+1].id]
                    if idx>=0 and idx<#c.items then combo_select(combo,idx) end
                    return true
                end
            end
            if event == ui_events.WINDOW_KEY_PRESSED and button_key(w, key) then return true end
        end
        if method=="SendMessage" then
            local name,event=...
            local child=find(w,name)
            if child and rawequal(state(child).links.target,w) then return send(w,name,event) end
        else
            local handler = w[method]
            if handler then return handler(w,...) end
            return false
        end
    end
end

-- Release modal dialogs registered to the engine-owned menu before the owner.
debug.getregistry()["xray.ui.close_owned"] = function(owner)
    for i=#dialogs,1,-1 do
        local dialog = dialogs[i]
        local ok,owned_by = pcall(function() return dialog.owner end)
        if rawequal(dialog, owner) or rawequal(state(dialog).links.target, owner) or (ok and rawequal(owned_by, owner)) then
            hide(dialog)
        end
    end
end

local function collect(widget, originX, originY, emitTexture, emitText)
    if not widget:IsShown() then return end
    local visual = state(widget)
    local position = widget:GetWndPos()
    local x,y = originX+position.x, originY+position.y
    local w,h = widget:GetWidth(),widget:GetHeight()
    if visual.centered then x,y=x-w/2,y-h/2 end

    local texture = visual.texture
    local button = visual.button
    if button then
        local current = not widget:IsEnabled() and "d" or (button.pressed or button.check) and "t" or button.hover and "h" or "e"
        if button.manual and button.manual >= 0 then current = ({[0]="e",[1]="d",[2]="h",[3]="t"})[button.manual] end
        local name = button.textures[current]
        texture = name and {name=name, source={0,0,0,0}, color=-1, stretch=true,
                            x=visual.button_offset[1], y=visual.button_offset[2]} or nil
        if visual.text then visual.text.color = button.colors[current] or button.colors.e end
    end
    if texture then
        local source = texture.source
        emitTexture(texture.name,x+texture.x,y+texture.y,w,h,
            source[1],source[2],source[3],source[4],texture.color,texture.stretch)
    end
    for _,child in ipairs(visual.children) do
        collect(child,x,y,emitTexture,emitText)
    end
    local combo=visual.combo
    if combo and combo.open then
        local count=math.min(combo.length,#combo.items)
        for i=1,count do
            local iy=y+20*i
            emitTexture("ui_inGame2_combobox_line_b",x,iy,w,20,0,0,0,0,-1,true)
            emitText(combo.items[combo.offset+i].text,"medium",x+5,iy,w-(combo.scroll and 21 or 5),20,-1,"l")
        end
        if combo.scroll and #combo.items>combo.length then
            emitTexture("ui_inGame2_combobox_line",x+w-16,y+20,16,count*20,0,0,0,0,-1,true)
        end
    end
    local caption = visual.text
    if caption and caption.value and caption.value ~= "" then
        emitText(caption.value,caption.font,x,y,w,h,caption.color,caption.align)
    end
end

debug.getregistry()["xray.ui.collect"] = function(emitTexture, emitText)
    for _,dialog in ipairs(dialogs) do
        collect(dialog,0,0,emitTexture,emitText)
    end
end
