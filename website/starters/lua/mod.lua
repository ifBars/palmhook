return function(vi)
    if vi.get_entity_model and vi.entity then
        vi.log(string.format("Model: 0x%X", vi.get_entity_model(vi.entity)))
    end
    if vi.get_perschar_outfit and vi.character then
        vi.log(string.format("Outfit: %d", vi.get_perschar_outfit(vi.character)))
    end
end
