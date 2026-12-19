-- Test script for INI auto-save functionality
-- This script validates the automatic save behavior on destruction

print("=== TEST INI AUTO-SAVE ===")

-- Test 1: save_at_end = true should auto-save on destruction
print("\n[Test 1] save_at_end=true with modifications")
do
    local ini = ini_file("\\test_autosave_1.ltx")
    ini:save_at_end(true)
    ini:set_readonly(false)
    ini:w_string("test_section", "key1", "value1")
    ini:w_string("test_section", "key2", "value2")
    print("  Created INI with 2 keys, save_at_end=true")
    -- When this scope ends, destructor should auto-save
end
print("  INI destroyed (should have auto-saved)")

-- Test 2: save_at_end = false should NOT auto-save
print("\n[Test 2] save_at_end=false with modifications")
do
    local ini = ini_file("\\test_autosave_2.ltx")
    ini:save_at_end(false)
    ini:set_readonly(false)
    ini:w_string("test_section", "key1", "value1")
    print("  Created INI with 1 key, save_at_end=false")
    -- When this scope ends, destructor should NOT auto-save
end
print("  INI destroyed (should NOT have auto-saved)")

-- Test 3: read_only = true should NOT auto-save
print("\n[Test 3] read_only=true with save_at_end=true")
do
    local ini = ini_file("\\test_autosave_3.ltx")
    ini:save_at_end(true)
    ini:set_readonly(true)
    -- Cannot write when readonly, but setting the flags
    print("  Created INI with read_only=true, save_at_end=true")
    -- When this scope ends, destructor should NOT auto-save (readonly)
end
print("  INI destroyed (should NOT have auto-saved due to readonly)")

-- Test 4: Multiple references - should save only once
print("\n[Test 4] Multiple references to same INI")
do
    local ini1 = ini_file("\\test_autosave_4.ltx")
    ini1:save_at_end(true)
    ini1:set_readonly(false)
    ini1:w_string("test_section", "key1", "value1")

    local ini2 = ini1  -- Second reference to same object
    print("  Created 2 references to same INI")

    ini2 = nil  -- Clear second reference
    collectgarbage("collect")
    print("  Cleared second reference (INI still alive)")

    -- When this scope ends, should save once
end
print("  All references destroyed (should save once)")

-- Test 5: Explicit save_as should still work
print("\n[Test 5] Explicit save_as with auto-save enabled")
do
    local ini = ini_file("\\test_autosave_5.ltx")
    ini:save_at_end(true)
    ini:set_readonly(false)
    ini:w_string("test_section", "key1", "value1")

    local fs = getFS()
    local path = fs:update_path("$game_saves$", "test_explicit.ltx")
    local success = ini:save_as(path)
    print("  Explicit save_as: " .. (success and "SUCCESS" or "FAILED"))

    ini:w_string("test_section", "key2", "value2")
    print("  Modified after explicit save")
    -- When destroyed, should auto-save to original path with key2
end
print("  INI destroyed (should auto-save with both keys)")

-- Test 6: Verify saved file can be read
print("\n[Test 6] Read back auto-saved file")
do
    local ini_write = ini_file("\\test_autosave_6.ltx")
    ini_write:save_at_end(true)
    ini_write:set_readonly(false)
    ini_write:w_string("verify", "test_key", "test_value_123")
    print("  Written INI with test data")
end
print("  INI destroyed (auto-saved)")

-- Small delay to ensure file is written
for i=1,100000 do end

do
    local ini_read = ini_file("\\test_autosave_6.ltx")
    if ini_read:section_exist("verify") and ini_read:line_exist("verify", "test_key") then
        local value = ini_read:r_string("verify", "test_key")
        if value == "test_value_123" then
            print("  VERIFY SUCCESS: Read back correct value")
        else
            print("  VERIFY FAILED: Got '" .. value .. "' instead of 'test_value_123'")
        end
    else
        print("  VERIFY FAILED: Section or line not found")
    end
end

print("\n=== ALL TESTS COMPLETED ===")
print("Check host logs for auto-save messages")
