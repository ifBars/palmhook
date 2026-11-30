-- Saving and resuming the probe's progress. These functions only turn text
-- into tables and back, so the host's tests can check them without a game.

local M = {}

M.STATE = "probe-state.json"
M.RESULTS = "probe-results.json"
M.CONFIG = "probe-config.json"

local function decode(text)
    if type(text) ~= "string" then
        return nil
    end
    local ok, value = pcall(json.decode, text)
    if ok and type(value) == "table" then
        return value
    end
    return nil
end
M.decode = decode

-- Where a new run starts. `plan_size` is the number of steps in this run's
-- plan; a save from a different plan starts over.
--
-- Returns the step to start from, the results so far, the key of the call
-- that was running when the last run ended (nil after a clean stop) and
-- whether the plan already finished.
function M.resume(state_text, results_text, plan_size)
    local state = decode(state_text)
    if not state or state.plan ~= plan_size then
        return 1, {}, nil, false
    end
    local results = decode(results_text) or {}
    local crashed = state.pending
    if type(crashed) == "string" then
        results[crashed] = {
            ok = false,
            crashed = true,
            args = state.args,
            error = "the run ended during this call; the game probably crashed here",
        }
    else
        crashed = nil
    end
    local next_step = math.tointeger(state.next) or 1
    return next_step, results, crashed, state.finished == true
end

-- The state saved before every call: the step to resume from (everything
-- before it is in the results file) and the call about to run.
function M.encode_state(plan_size, next_step, pending, args, finished)
    return json.encode({
        plan = plan_size,
        next = next_step,
        pending = pending,
        args = args,
        finished = finished or false,
    })
end

-- True when a key crashed an earlier run and must not be called again.
function M.crashed(results, key)
    local entry = results[key]
    return type(entry) == "table" and entry.crashed == true
end

return M
