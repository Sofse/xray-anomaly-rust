local function capture()
    local a = level.object_by_id(0)
    if not a then return end
    local p = a:position()
    local x = p.x
    p.x = x + 7
    local b = level.object_by_id(0)
    local q = b:position()
    log(string.format("XR_LIVE %d %.9g %.9g %.9g %d %d %d %d", b:id(), q.x, q.y, q.z,
           b:level_vertex_id(), rawequal(a,b) and 1 or 0, q.x == x and 1 or 0,
           level.object_by_id(65535) == nil and 1 or 0))
    return true
end
function on_game_start()
    RegisterScriptCallback("actor_on_first_update", function()
        if capture() then
            level.object_by_id(0):set_actor_position(vector():set(0.1,0.2,0.1),true,false)
            assert(capture())
            get_console():execute("flush")
            get_console():execute("quit")
        end
    end)
end
if rawget(_G, "XR_LIVE_CAPTURE") then assert(capture()) end
