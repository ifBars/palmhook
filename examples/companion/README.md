# Palmhook companion

The in-title side of Palmhook and story co-op. ScarlettPort loads this DLL through the [companion ABI](../../docs/companion-abi.md) and calls it once per game frame on a title script thread. The companion reaches the game only through the Palmhook SDK's ScarlettPort-profile backend. It shares session state with the Palmhook multiplayer server from a worker thread.

> **Reference only.** This crate builds only beside the Palmhook multiplayer and story co-op crates, which are not part of this repository yet. It is here as a larger example of a companion that uses the SDK: an observer, a co-op bench and a record/replay mode. The story co-op parts have not run in game yet.

## Build and test

```powershell
cargo test --locked
cargo build --locked --release
```

The DLL is `palmhook_companion.dll` in the target folder's `release` directory. The tests run companion runtimes over fake titles. Two runtimes share a story server, on loopback and through a relay with one companion hosting, and each drives the other's protagonist.

`tests/impairment.rs` measures how far the puppet trails the owner's true position with added network latency. Run it with `cargo test --release --test impairment -- --ignored --nocapture`. Set `VI_IMPAIRMENT_RECEIPT` to keep a JSON receipt.

## Testing with one game instance

Two instances on one PC are not practical while the title runs at about 10 FPS. The bench needs only one.

**Bench: your controller drives the partner.** You play the protagonist the save gives you with the keyboard. A controller drives the other protagonist through the same puppet planner and natives that network co-op uses. The left stick moves her relative to the gameplay camera, a light push walks and a full push runs. Hold A to sprint and press X to jump. View/Back hands her back to her story schedule; press it again to take her back. A short leash keeps the steered target within 3 m of her, so a wall makes it wait instead of forcing a teleport.

The engine must hide the controller from the title, otherwise it would move both protagonists:

```powershell
$env:SCARLETT_HIDE_PADS = '0'            # the controller's XInput slot (check with pad_probe)
$env:SCARLETT_SCRIPT_HOOK = 'tick'
$env:SCARLETT_COMPANION = '<path>\palmhook_companion.dll'
$env:VI_COMPANION_MODE = 'bench'
$env:VI_COMPANION_MUTATION = '1'
$env:VI_COMPANION_LOG = '<receipt.json>'
```

`cargo run --example pad_probe -- 0 10` reads slot 0 for 10 seconds and prints what the bench sees. It runs without the game.

The stick-to-world mapping uses the GTA V heading convention (0° is +Y, counter-clockwise). The receipt records `camera_yaw`. If the partner runs the wrong way on the first run, set `VI_BENCH_FLIP_YAW=1`, or `VI_BENCH_FRAME=world` to steer in world axes.

**Record and replay: a real run drives the partner.** `VI_COMPANION_RECORD=<file.jsonl>` records the local protagonist's stream in any mode. A later run from the same save with `VI_COMPANION_MODE=replay`, `VI_COMPANION_MUTATION=1` and `VI_REPLAY_FILE=<file.jsonl>` plays it back as the partner's network stream. That exercises the network puppet path without a network. `VI_REPLAY_DELAY_MS` adds simulated latency, and `VI_REPLAY_LOOP=1` repeats the recording.

Bench and replay refuse to start without `VI_COMPANION_MUTATION=1`. Bench also refuses unless `SCARLETT_HIDE_PADS` includes its slot (`VI_BENCH_PAD`, default 0).

## Startup checks

The companion declines to start, and the engine then refuses the launch, when:

- the engine speaks another ABI version
- the executable's BLAKE3 differs from the supported profile (`b99f876b…9e93`)
- the settings below are invalid

It then checks every profiled wrapper's leading bytes and embedded hash in the mapped image. It uses only the natives that pass. The adapters' real-image tests check that all 1,191 pass in the real executable after the runtime's loader maps it, without running title code.

## Settings

| Variable | Meaning |
| --- | --- |
| `VI_COMPANION_MODE` | `observe` (default) reads identity, both protagonists' state and the phase predicates, and changes nothing. `coop` also streams the local protagonist and drives the partner. `bench` and `replay` drive the partner from a controller or a recording; see above. |
| `VI_COMPANION_MUTATION` | `1` lets `coop` call state-changing natives (puppet tasks, corrections). Off by default. It is refused in `observe`. |
| `VI_COOP_ENDPOINT` | Where a guest joins: `loopback:PORT`, `direct:HOST:PORT` or `relay:HOST:PORT` |
| `VI_COOP_CODE` | Join code for direct, relay and hosting for other machines |
| `VI_COOP_HOST` | `1` makes this companion host the room. It joins its own room over loopback and is the story authority: in the `prologue` room it publishes the phase it observes. |
| `VI_COOP_HOST_LISTEN`, `VI_COOP_HOST_RELAY` | Host: accept players directly on `IP:PORT`, and/or host through a relay |
| `VI_COOP_ROOM` | Room, default `story`. `VI_COOP_PORT` is the older form of `loopback:PORT`. |
| `VI_BENCH_PAD`, `VI_BENCH_FRAME`, `VI_BENCH_FLIP_YAW` | Bench controller slot (0-3), `camera` or `world` steering, and yaw sign |
| `VI_COMPANION_RECORD` | Record the local protagonist's samples to a JSON-lines file |
| `VI_REPLAY_FILE`, `VI_REPLAY_DELAY_MS`, `VI_REPLAY_LOOP` | Replay mode's recording, added latency and looping |
| `VI_COMPANION_LOG` | JSON receipt path, rewritten every 2 seconds and at shutdown. It covers ticks, threads, errors, identity, the last samples, the suspension state and the link status. |

Each tick in `coop`:

1. Read the phase predicates. During a switch, fade, load or cinematic camera, hand the partner back and forget all handles.
2. Resolve the local protagonist and the partner's ped.
3. Sample the local actor and offer the sample to the link.
4. Push the partner's newest streamed state into the puppet planner. With mutation enabled, apply the planner's commands to the partner ped.
