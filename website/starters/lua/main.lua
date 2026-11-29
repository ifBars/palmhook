local natives = require("natives").demo()

local entity = 1
local character = 1
local before = natives:get_perschar_outfit(character)
natives:set_perschar_outfit(character, 12)

print(string.format("Model: 0x%X", natives:get_entity_model(entity)))
print(string.format("Outfit: %d -> %d", before, natives:get_perschar_outfit(character)))
