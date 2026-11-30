-- native-probe: calls the catalog's read-only natives one per tick against
-- the player and a few nearby entities, to find natives that crash the game
-- or misbehave. See README.md.
--
-- The Lua host writes a tick's log lines after the tick ends, so a line
-- logged just before a crashing call would be lost. The probe therefore
-- announces each call one tick ahead ("probe: calling NAME(args)") and makes
-- it on the next tick ("probe: NAME -> result"). If the game crashes, the
-- receipt's last probe line names the culprit, and probe-state.json says
-- which call was running. The next run marks that call as crashed, skips it
-- and carries on.

local plan = require("plan")
local state = require("state")

local SETTLE_MS = 3000 -- wait after the player ped first appears
local RADIUS = 50.0 -- metres searched for a nearby ped and vehicle
local FLUSH_EVERY = 25 -- results are saved after this many steps
local MAX_SKIPS_PER_TICK = 50 -- steps recorded without a call, per tick
local MAX_TEXT = 200

local REL_PLAYER = 0x6F0783F5 -- relationship group PLAYER

local ctx = {} -- player, pos, model, vehicle, ped, vset, pset, item
local labels = {} -- tostring(entity) -> "player", "ped", "vehicle"
local joaat
local steps -- discovery, then plan, then optional writes, then cleanup
local work_start -- index of the first saved step (the plan's first)
local results = {}
local cursor = 1
local saved_next = 1
local since_flush = 0
local announced -- the step called on the next tick
local started_at
local finished = false
local store

local function clip(text)
    text = tostring(text)
    if #text > MAX_TEXT then
        return text:sub(1, MAX_TEXT) .. "..."
    end
    return text
end

local function show(value)
    if value == nil then
        return "nil"
    end
    if type(value) == "userdata" then
        local label = labels[tostring(value)]
        if label then
            return label
        end
    end
    if math.type(value) == "integer" then
        return string.format("%d", value)
    end
    return tostring(value)
end

local function join(values, n)
    local parts = {}
    for i = 1, n do
        parts[i] = show(values[i])
    end
    return table.concat(parts, ", ")
end

local function save(name, text)
    if not store then
        return
    end
    local ok, err = pcall(store.save, name, text)
    if not ok then
        store = nil
        return err
    end
end

local function save_results()
    local err = save(state.RESULTS, json.encode(results))
    since_flush = 0
    return err
end

-- Arguments for a plan entry: the player for the first entity, a vehicle for
-- vehicle natives, a nearby ped for a second entity, the player's position
-- for vectors, 0 for the player index and other integers.
local function arguments(entry)
    local name, namespace, codes = entry[1], entry[2], entry[3]
    local args, entities, ints = {}, 0, 0
    local itemsets = namespace == "ITEMSETS" or name:find("ITEMSET", 1, true)
    for i = 1, #codes do
        local code = codes:sub(i, i)
        local value
        if code == "e" then
            entities = entities + 1
            local wants_vehicle = (entities == 1 and namespace == "VEHICLE")
                or (entities == 2 and name:find("VEHICLE", 1, true))
            if wants_vehicle then
                if not ctx.vehicle then
                    return nil, "no vehicle found nearby"
                end
                value = ctx.vehicle
            elseif entities == 2 and ctx.ped then
                value = ctx.ped
            else
                value = ctx.player
            end
        elseif code == "i" or code == "u" then
            ints = ints + 1
            if itemsets then
                if not ctx.pset then
                    return nil, "no item set"
                end
                if name:find("INDEXED", 1, true) and ints == 1 then
                    value = 0
                else
                    value = ctx.pset
                end
            elseif name:find("ITEM", 1, true) then
                if not ctx.item then
                    return nil, "no item"
                end
                value = ctx.item
            else
                value = 0
            end
        elseif code == "f" then
            local wide = name:find("RADIUS", 1, true) or name:find("RANGE", 1, true)
                or name:find("DIST", 1, true) or name:find("NEAR", 1, true)
                or name:find("AREA", 1, true)
            value = wide and 20.0 or 1.0
        elseif code == "b" then
            value = false
        elseif code == "h" then
            if name:find("WEAPON", 1, true) then
                value = joaat("WEAPON_UNARMED")
            elseif name:find("RELATIONSHIP", 1, true) then
                value = REL_PLAYER
            elseif name:find("MODEL", 1, true) and ctx.model then
                value = ctx.model
            else
                value = 0
            end
        elseif code == "m" then
            value = ctx.model or 0
        elseif code == "v" then
            value = ctx.pos
        end
        if value == nil then
            return nil, "no value for argument " .. i
        end
        args[i] = value
    end
    return args
end

-- A step that calls one native. `make` returns the arguments (or nil and a
-- reason), `after` sees the results.
local function call_step(key, name, make, after)
    return { key = key, name = name, make = make, after = after }
end

local function plan_step(entry)
    local step = call_step(entry[1], entry[1], function()
        return arguments(entry)
    end)
    step.skip = entry.skip
    return step
end

local function discovery(vi)
    local list = {}
    local function add(key, name, make, after)
        list[#list + 1] = call_step("discover:" .. key, name, make, after)
    end
    add("position", "GET_ENTITY_COORDS", function()
        return { ctx.player }
    end, function(pos)
        ctx.pos = pos
    end)
    add("model", "GET_ENTITY_MODEL", function()
        return { ctx.player }
    end, function(model)
        ctx.model = model
    end)
    if not vi.mutation then
        return list -- CREATE_ITEMSET changes the game, so no nearby entities
    end
    add("vehicle-set", "CREATE_ITEMSET", function()
        return { true }
    end, function(set)
        ctx.vset = set
    end)
    add("vehicles", "_GET_ENTITIES_NEAR_POINT", function()
        if not (ctx.vset and ctx.pos) then
            return nil, "no item set"
        end
        return { ctx.pos, RADIUS, ctx.vset, 2 }
    end, function(count)
        ctx.vehicles = count
    end)
    add("vehicle-item", "GET_INDEXED_ITEM_IN_ITEMSET", function()
        if not ctx.vehicles or ctx.vehicles < 1 then
            return nil, "no vehicle within " .. RADIUS .. " m"
        end
        return { 0, ctx.vset }
    end, function(item)
        ctx.vitem = item
    end)
    add("vehicle", "_GET_ENTITY_FROM_ITEM", function()
        if not ctx.vitem then
            return nil, "no vehicle item"
        end
        return { ctx.vitem }
    end, function(entity)
        ctx.candidate = entity
    end)
    add("vehicle-check", "IS_ENTITY_A_VEHICLE", function()
        if not ctx.candidate then
            return nil, "no vehicle entity"
        end
        return { ctx.candidate }
    end, function(yes)
        if yes then
            ctx.vehicle = ctx.candidate
            labels[tostring(ctx.vehicle)] = "vehicle"
        end
        ctx.candidate = nil
    end)
    add("ped-set", "CREATE_ITEMSET", function()
        return { true }
    end, function(set)
        ctx.pset = set
    end)
    add("peds", "_GET_ENTITIES_NEAR_POINT", function()
        if not (ctx.pset and ctx.pos) then
            return nil, "no item set"
        end
        return { ctx.pos, RADIUS, ctx.pset, 1 }
    end, function(count)
        ctx.peds = count
    end)
    -- The first few items: the player is usually one of them.
    for index = 0, 3 do
        add("ped-item-" .. index, "GET_INDEXED_ITEM_IN_ITEMSET", function()
            if ctx.ped or not ctx.peds or ctx.peds <= index then
                return nil, "not needed"
            end
            return { index, ctx.pset }
        end, function(item)
            ctx.pitem = item
        end)
        add("ped-" .. index, "_GET_ENTITY_FROM_ITEM", function()
            if ctx.ped or not ctx.pitem then
                return nil, "not needed"
            end
            return { ctx.pitem }
        end, function(entity)
            if entity and entity ~= ctx.player then
                ctx.ped, ctx.item = entity, ctx.pitem
                labels[tostring(entity)] = "ped"
            end
            ctx.pitem = nil
        end)
    end
    return list
end

-- Optional writes on the player only: read a value, write the same value
-- back, read it again. Off unless probe-config.json has "player_writes": true.
local function writes()
    local list = {}
    local function round_trip(getter, setter, make_get, make_set)
        local before
        list[#list + 1] = call_step("write:" .. getter .. ":before", getter, make_get, function(value)
            before = value
        end)
        list[#list + 1] = call_step("write:" .. setter, setter, function()
            if before == nil then
                return nil, "no value read"
            end
            return make_set(before)
        end)
        list[#list + 1] = call_step("write:" .. getter .. ":after", getter, make_get, function(value)
            if value ~= before then
                return "read back " .. show(value) .. ", wrote " .. show(before)
            end
        end)
    end
    local player = function()
        return { ctx.player }
    end
    round_trip("GET_ENTITY_HEALTH", "SET_ENTITY_HEALTH", player, function(v)
        return { ctx.player, v }
    end)
    round_trip("GET_ENTITY_HEADING", "SET_ENTITY_HEADING", player, function(v)
        return { ctx.player, v }
    end)
    round_trip("GET_PED_RELATIONSHIP_GROUP_HASH", "SET_PED_RELATIONSHIP_GROUP_HASH", player, function(v)
        return { ctx.player, v }
    end)
    round_trip("GET_MAX_WANTED_LEVEL", "SET_MAX_WANTED_LEVEL", function()
        return {}
    end, function(v)
        return { v }
    end)
    list[#list + 1] = call_step("write:SET_PED_MOVE_RATE_OVERRIDE", "SET_PED_MOVE_RATE_OVERRIDE", function()
        return { ctx.player, 1.0 }
    end)
    return list
end

local function cleanup()
    return {
        call_step("cleanup:vehicle-set", "DESTROY_ITEMSET", function()
            if not ctx.vset then
                return nil, "no item set"
            end
            return { ctx.vset }
        end),
        call_step("cleanup:ped-set", "DESTROY_ITEMSET", function()
            if not ctx.pset then
                return nil, "no item set"
            end
            return { ctx.pset }
        end),
    }
end

local function record(step, entry)
    results[step.key] = entry
    since_flush = since_flush + 1
end

local function call(vi, step)
    local fn = vi.natives[step.name]
    local packed = table.pack(pcall(fn, table.unpack(step.args, 1, step.args.n)))
    local args = join(step.args, step.args.n)
    if not packed[1] then
        local message = clip(packed[2])
        vi.log("probe: " .. step.key .. " error: " .. message)
        record(step, { ok = false, args = args, error = message })
        return
    end
    local text = join({ table.unpack(packed, 2, packed.n) }, packed.n - 1)
    local problem
    if step.after then
        problem = step.after(table.unpack(packed, 2, packed.n))
    end
    vi.log("probe: " .. step.key .. " -> " .. clip(text) .. (problem and (" (" .. problem .. ")") or ""))
    record(step, { ok = problem == nil, args = args, result = clip(text), error = problem })
end

-- Move to the next step that needs a call, recording the rest. Returns the
-- step to announce, or nil at the end.
local function next_call(vi)
    local skipped = 0
    while cursor <= #steps and skipped < MAX_SKIPS_PER_TICK do
        local step = steps[cursor]
        local index = cursor
        cursor = cursor + 1
        local before_work = index < work_start
        if not before_work and index < saved_next then
            -- Done in an earlier run.
        elseif state.crashed(results, step.key) then
            vi.log("probe: skipping " .. step.key .. " (it crashed an earlier run)")
        elseif step.skip then
            record(step, { ok = false, skipped = true, error = "skipped: " .. step.skip })
            skipped = skipped + 1
        elseif not vi.natives[step.name] then
            record(step, { ok = false, skipped = true, error = "not available on this runtime" })
            skipped = skipped + 1
        else
            local signature = vi.signature and vi.signature(step.name)
            if signature and signature:find("refused unless", 1, true) then
                record(step, { ok = false, skipped = true, error = "skipped: " .. signature })
                skipped = skipped + 1
            else
                local args, why = step.make()
                if args then
                    args.n = #args
                    step.args = args
                    step.index = index
                    return step
                end
                record(step, { ok = false, skipped = true, error = "not called: " .. tostring(why) })
                skipped = skipped + 1
            end
        end
    end
    return nil
end

local function flush_if_due(force)
    if force or since_flush >= FLUSH_EVERY then
        save_results()
        if cursor > work_start then
            saved_next = math.max(saved_next, cursor)
        end
    end
end

local function finish(vi)
    finished = true
    save_results()
    local size = #steps - work_start + 1
    save(state.STATE, state.encode_state(size, size + 1, nil, nil, true))
    local counts = { ok = 0, failed = 0, skipped = 0, crashed = 0 }
    for _, entry in pairs(results) do
        local kind = entry.crashed and "crashed" or entry.skipped and "skipped"
            or entry.ok and "ok" or "failed"
        counts[kind] = counts[kind] + 1
    end
    vi.log(string.format("probe: done ok=%d failed=%d skipped=%d crashed=%d", counts.ok,
        counts.failed, counts.skipped, counts.crashed))
end

local function start(vi)
    joaat = vi.joaat
    if vi.save and vi.load then
        store = { save = vi.save, load = vi.load }
    end
    local config = store and state.decode(store.load(state.CONFIG)) or {}
    steps = discovery(vi)
    work_start = #steps + 1
    for _, entry in ipairs(plan) do
        steps[#steps + 1] = plan_step(entry)
    end
    if config.player_writes and vi.mutation then
        for _, step in ipairs(writes()) do
            steps[#steps + 1] = step
        end
    end
    for _, step in ipairs(cleanup()) do
        steps[#steps + 1] = step
    end
    local size = #steps - work_start + 1
    local crashed, done
    if store then
        local next_work
        next_work, results, crashed, done = state.resume(store.load(state.STATE), store.load(state.RESULTS), size)
        saved_next = work_start + next_work - 1
    end
    vi.log(string.format("probe: %d steps (%d natives in the plan), %s, %s", size, #plan,
        store and "resuming from step " .. (saved_next - work_start + 1) or "no vi.save: results only in this log",
        vi.mutation and "changes allowed" or "changes refused: no nearby entities"))
    if crashed then
        vi.log("probe: " .. crashed .. " was running when the last run ended; marked crashed, skipping it")
        save_results()
        save(state.STATE, state.encode_state(size, saved_next - work_start + 1))
    end
    if done then
        finished = true
        vi.log("probe: finished in an earlier run; delete " .. state.STATE .. " to run again")
    end
end

return function(vi)
    if finished then
        return
    end
    local player = vi.player_ped()
    if not player then
        started_at = nil
        return
    end
    local now = vi.game_timer()
    if not started_at then
        started_at = now
        if not steps then
            start(vi)
            if finished then
                return
            end
        end
    end
    if not ctx.player or ctx.player ~= player then
        if now - started_at < SETTLE_MS then
            return
        end
        ctx.player = player
        labels[tostring(player)] = "player"
    end

    if announced then
        local step = announced
        announced = nil
        call(vi, step)
    end
    flush_if_due(false)

    local step = next_call(vi)
    if step then
        announced = step
        local args = join(step.args, step.args.n)
        vi.log("probe: calling " .. step.name .. "(" .. args .. ")"
            .. (step.key ~= step.name and (" [" .. step.key .. "]") or ""))
        local resume = math.max(1, saved_next - work_start + 1)
        save(state.STATE, state.encode_state(#steps - work_start + 1, resume, step.key, args))
    elseif cursor > #steps then
        finish(vi)
    end

    if vi.host.capabilities.overlay then
        vi.draw_text(24, 24, string.format("native-probe %d/%d", math.max(0, cursor - work_start),
            #steps - work_start + 1))
    end
end
