# Reporting native issues

Every native in the SDK was checked against the executable, but the checks show only that Palmhook calls the wrapper correctly. What a native does in the game is known only for the ones someone watched. Your report is how a native moves from "calls correctly" to "does what its name says".

Use the **Native not working** issue form. This page explains each field and how to capture the evidence.

## What to include

| Field | Where to find it |
| --- | --- |
| Native name and hash | The name as in the SDK (`SET_ENTITY_HEALTH`) and its 64-bit hash. The trace has both. |
| Runtime and version | For example ScarlettPort 0.5.7 with the Palmhook adapter, or VIctory-NVIDIA v2026.11.28.03 (`f4608f0`). The menu receipt's `host` field has the name and version. |
| Game build hash | The `build` field of the hook receipt. Supported: `b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93`. |
| Mod and SDK version | Your mod's name and version, and the Palmhook tag or commit it was built with. |
| The call | The arguments you passed, as code or as the trace's `args`. |
| Expected and actual | What you expected the game to do, and what it did. "Nothing visible" is a useful answer. |
| Receipt excerpt | The trace line(s) for the call, and the `init` line of the menu or companion receipt. |
| Mutation | Whether `VI_COMPANION_MUTATION=1` was set. Changes are refused without it. |

Describe what you saw in words. Do not attach screenshots or video of the game, game files, or anything extracted from them.

## Capture the evidence

Set these in the PowerShell window you start the runtime from (use `VICTORY_` instead of `SCARLETT_` on VIctory-NVIDIA):

```powershell
$env:SCARLETT_SCRIPT_HOOK_LOG = "$env:TEMP\palmhook-hook.json"
$env:PALMHOOK_TRACE_NATIVES   = "$env:TEMP\palmhook-trace.jsonl"
$env:VI_MOD_MENU_LOG          = "$env:TEMP\palmhook-menu.jsonl"      # if you use the menu
$env:VI_COMPANION_LOG         = "$env:TEMP\palmhook-companion.json"  # if you use the story companion
```

Then reproduce the problem once, and close the game.

### The native trace

`PALMHOOK_TRACE_NATIVES=<file.jsonl>` records every native call that reaches the backend, one JSON line each. Mods built with `palmhook::export_mod!` and the mod menu turn it on when the variable is set.

```json
{"seq":42,"native":"SET_ENTITY_HEALTH","args":["Entity(EntityRef(3))","Int(200)"],"hash":"0x...","rva":"0x...","arg_cells":["0x...","0x...","0x..."],"result_cells":[],"status":"ok","result":"Unit"}
```

| Field | Meaning |
| --- | --- |
| `seq` | Call number in this run |
| `native`, `hash`, `rva` | Which native, and the wrapper address in this build |
| `args` | The SDK values you passed |
| `arg_cells` | The 8-byte cells the wrapper reads, as sent. Entity handles appear here as the game's own values. |
| `result_cells` | The cells the wrapper wrote |
| `status` | `ok`, or `error` with the reason in `error` |

Calls refused before the game is reached (wrapper not verified, mutation off, a native on the hazard list) appear with `status: error` and no cells. Calls rejected by the SDK's argument checks never reach the backend and are not traced.

The trace writes and flushes one line per call, so it slows the game down; turn it on only to capture a problem. It stops after 10,000 lines unless you set `PALMHOOK_TRACE_NATIVES_MAX`. The mod menu calls some natives every frame (density options), so the limit fills quickly; reproduce soon after loading.

Find the lines for your call (search for the native's name) and paste them into the issue, with a few lines before and after.

### The receipts

- **Hook receipt** (`SCARLETT_SCRIPT_HOOK_LOG` or `VICTORY_SCRIPT_HOOK_LOG`): one JSON object with the game build, the hook mode, tick counts and call statuses. Paste `build`, `mode`, `ticks` and `companion_calls`.
- **Menu receipt** (`VI_MOD_MENU_LOG`): JSON lines. Paste the first line (`"kind":"init"`: verified and failed wrappers, mutation, host) and the `event` lines around the item you used. Each shows the menu event and the message it showed.
- **Companion receipt** (`VI_COMPANION_LOG`): the story companion's state, rewritten every 2 seconds.

### Mutation on or off

Try the call with `VI_COMPANION_MUTATION=1`. Without it every state-changing native is refused, which looks like "nothing happened". Say which you used.

## Before you file

- Check that `verified_wrappers` in the menu receipt is 1442 and `failed_wrappers` is 0. Fewer means the runtime or game build differs; file a bug report instead.
- For generated natives (no typed helper), the argument types come from RDR2 and may not mean the same thing here. That is worth reporting, with what you tried.
- Search the existing issues for the native's name, and check [In-game notes](in-game-notes.md) for natives already known to crash or misbehave.
- If the game crashes, the trace's last line is usually the culprit. Include the runtime's crash log lines (exception code and address). To probe many natives in one run, use the [native probe](../examples/lua/native-probe/README.md).
