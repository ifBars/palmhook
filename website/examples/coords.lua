-- Log the shared entity's position and heading about once a second.
-- Each native is optional: a backend offers only what it can run.
local ticks = 0

return function(vi)
  ticks = ticks + 1
  if ticks % 30 ~= 0 or not vi.entity then
    return
  end
  if vi.does_entity_exist and not vi.does_entity_exist(vi.entity) then
    vi.log("Entity is gone")
    return
  end
  if vi.get_entity_coords then
    local x, y, z = vi.get_entity_coords(vi.entity)
    local heading = vi.get_entity_heading and vi.get_entity_heading(vi.entity) or 0
    vi.log(string.format("Position %.2f, %.2f, %.2f facing %.0f", x, y, z, heading))
  end
end
