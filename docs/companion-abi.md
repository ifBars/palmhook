# Companion ABI

A companion is a DLL that a runtime loads into the game process to run mod code on a game script thread. Every Palmhook mod is a companion. The host side is the `palmhook-host` crate in [`crates/palmhook-host`](../crates/palmhook-host), which each runtime links through a thin adapter (see [Other runtimes](install/other-forks.md)). ScarlettPort and VIctory-NVIDIA carry it through the patches in [`adapters/`](../adapters/README.md).

**Rust mods do not need this page.** `palmhook::export_mod!` implements versions 2 and 3 for you (see [Your first mod](first-mod.md)). This page is for writing a companion in another language, or for runtime authors.

A runtime loads every `*.dll` in the `mods` folder beside its executable (`scarlett.exe`, `victory.exe`), in file-name order, plus any listed in `<PREFIX>COMPANION` (separated by `;`). Each setting is read as `PALMHOOK_<NAME>` first, then as the runtime's own name: `SCARLETT_COMPANION` on ScarlettPort, `VICTORY_COMPANION` on VIctory-NVIDIA.

The [mod menu](mod-menu.md) implements versions 2 and 3 by hand (`crates/palmhook-menu/src/lib.rs`), and runs in game on ScarlettPort. The story co-op companion in `examples/companion` implements versions 1 and 3.

## Entry point

```c
const ViCompanionV1* vi_companion_init_v3(const ViHostV3* host); // preferred
const ViCompanionV1* vi_companion_init_v2(const ViHostV2* host);
const ViCompanionV1* vi_companion_init_v1(const ViHostV1* host);
```

The engine calls the newest entry point the DLL exports, `vi_companion_init_v3`, then `vi_companion_init_v2`, then `vi_companion_init_v1`, once, before title code runs. It returns a `ViCompanionV1` record whose `version` is the version of the entry point called (2 from `vi_companion_init_v2`, 3 from `vi_companion_init_v3`); the engine refuses any other. Export older entry points as well to keep working on older hosts. Hosts before version 3 never call `vi_companion_init_v3`. Return null to decline, for example on an unsupported build or invalid settings. The host record stays valid for the life of the process.

```c
struct ViHostV1 {            // 72 bytes
  uint32_t size;             // sizeof(ViHostV1)
  uint32_t version;          // 1
  uint64_t image_base;       // mapped title image
  uint64_t image_size;
  uint8_t  build_blake3[32]; // BLAKE3 of the original executable
  int32_t (*call_wrapper)(uint32_t rva, uint64_t* args, uint64_t* results);
  void    (*log)(uint32_t level, const uint8_t* text, size_t len); // 0 error .. 3 debug
};

struct ViCompanionV1 {       // 24 bytes
  uint32_t size;
  uint32_t version;          // 1
  void (*tick)(const ViTickV1* tick);
  void (*shutdown)(void);    // best effort
};

struct ViTickV1 {            // 24 bytes
  uint32_t size;
  uint32_t game_timer;       // the title timer value that started this tick
  uint64_t sequence;         // 1, 2, ...
  uint32_t thread_id;
  uint32_t reserved;
};
```

## Version 2: overlay and input capture

```c
struct ViHostV2 {            // 104 bytes; the first 72 are ViHostV1's
  /* ViHostV1 fields, version = 2 */
  uint32_t owner;            // this companion's id for the calls below
  uint32_t reserved;
  int32_t (*overlay_submit)(uint32_t owner, uint32_t layer, const uint8_t* pixels,
                            uint32_t width, uint32_t height, uint32_t stride, int32_t x, int32_t y);
  int32_t (*display_size)(uint32_t* width, uint32_t* height);
  int32_t (*input_capture)(uint32_t owner, const uint64_t* keys /* 4 words */, uint32_t pad_buttons);
};
```

- `overlay_submit` shows premultiplied RGBA8 `pixels`, `height` rows `stride` bytes apart, with the top left corner at `x, y` on the presented picture, over the title's. Each owner has four layers (0 to 3), drawn in order; a new picture replaces the layer's last. Null `pixels` hides the layer. The engine copies the pixels before returning, so the buffer can be reused at once. Pictures are at most 4096 pixels each way. Returns 0, or -1 when refused. Submit only when the picture changes: each submit is uploaded to the card once and drawn every frame until replaced.
- `display_size` gives the presented picture's size in pixels: 0 on success, -1 before the first present. Lay pictures out for it.
- `input_capture` keeps inputs from the title until the next call: `keys` is a set of Windows virtual keys (bit `vk % 64` of word `vk / 64`), `pad_buttons` an XInput `wButtons` mask applied to every host pad. All zero releases them. The companion still reads those inputs itself (`GetAsyncKeyState`, `XInputGetState`). Capture only while the inputs are in use.
- These three may be called from any thread. Shutdown hides the companion's pictures and releases its inputs.

## Version 3: host description

```c
struct ViHostV3 {            // 144 bytes; the first 104 are ViHostV2's
  /* ViHostV2 fields, version = 3 */
  const uint8_t* host_name;      // UTF-8, host_name_len bytes, then a zero byte
  size_t   host_name_len;
  const uint8_t* host_version;   // UTF-8, the same way
  size_t   host_version_len;
  uint64_t capabilities;
};
```

- `host_name` names the runtime: `ScarlettPort` or `VIctory-NVIDIA`. `host_version` is that runtime's version. Both stay valid for the life of the process.
- `capabilities` says what the runtime does with the version 2 functions. Bit 0: it draws `overlay_submit` pictures. Bit 1: it keeps `input_capture` inputs from the title. Bit 2: it reports the presented size to `display_size`. The other bits are reserved and zero. The functions can always be called; without its bit, a function's effect is not seen (no picture drawn, the title still sees the inputs, `display_size` stays -1).
- The build hash, not the runtime, decides which wrappers exist. A companion checks `build_blake3` and verifies its wrappers as before; the host description is for logs, receipts and features that depend on the runtime.

## Rules

- `tick` runs on a title script thread, at most once per change of the title's game timer: once per game frame, and not at all while the game is paused. Keep it bounded. Do network and file I/O on your own threads.
- `call_wrapper` calls the native wrapper at an image RVA. It supplies a context whose fields are the argument pointer (`+0x00`), the result pointer (`+0x08`) and a zero status (`+0x10`). Pass at least 16 argument cells and 4 result cells, 8 bytes each.
- `call_wrapper` returns 0 on success. It returns -1 when the RVA does not start like a native wrapper, -2 outside `tick` or off the ticking thread, and -3 for a null buffer.
- The engine checks only that an address looks like a wrapper. The companion must verify that each wrapper it uses carries the expected hash, as `palmhook::scarlett::wrapper_matches` does, and must encode arguments in the layout that build uses. `palmhook::scarlett` holds the supported title profile.
- Panics must not cross the boundary. Build Rust companions with `panic = "abort"` or catch unwinds in every export.
- A companion is trusted in-process code. The ABI provides compatibility checks, not a sandbox.
