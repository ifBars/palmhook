local Natives = {}
Natives.__index = Natives

function Natives.new(invoke)
    assert(type(invoke) == "function", "expected a native backend")
    return setmetatable({ invoke = invoke }, Natives)
end

function Natives:get_entity_model(entity)
    return self.invoke("GET_ENTITY_MODEL", entity)
end

function Natives:get_perschar_outfit(character)
    return self.invoke("_GET_PERSCHAR_OUTFIT", character)
end

function Natives:set_perschar_outfit(character, outfit)
    return self.invoke("_SET_PERSCHAR_OUTFIT", character, outfit)
end

function Natives.demo()
    local current_outfit = 7
    return Natives.new(function(operation, id, outfit)
        assert(id == 1, "the example backend only has entity and character 1")
        if operation == "GET_ENTITY_MODEL" then return 0x1234 end
        if operation == "_GET_PERSCHAR_OUTFIT" then return current_outfit end
        if operation == "_SET_PERSCHAR_OUTFIT" then
            assert(type(outfit) == "number" and outfit % 1 == 0 and outfit >= 0 and outfit <= 4294967295, "expected a 32-bit outfit ID")
            current_outfit = outfit
            return
        end
        error("unsupported native: " .. operation)
    end)
end

return Natives
