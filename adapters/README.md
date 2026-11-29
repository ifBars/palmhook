# Runtime adapters

Players do not use this folder. The installer (coming with the first release) downloads ready-built runtimes (see [installer/README.md](../installer/README.md)).

These patches add the Palmhook mod host to each runtime. They are for:

- **CI**, which builds the Palmhook-enabled runtimes from each upstream tag plus its patch (`.github/workflows/runtime-builds.yml`);
- **runtime maintainers** who want to merge mod support into their runtime (see [Other runtimes](../docs/install/other-forks.md));
- **developers** who build an enabled runtime themselves.

| Folder | Runtime | Base commit | In game |
| --- | --- | --- | --- |
| [`scarlettport`](scarlettport/README.md) | [ScarlettPort](https://github.com/ZigZagBoi1/ScarlettPort) 0.5.7 | `e47f23f` | Mod menu verified |
| [`victory-nvidia`](victory-nvidia/README.md) | [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | `63b902f` | Mod menu verified |

Each patch is plain `git diff` output against its base commit and touches four places: install and shutdown in the runtime's `run.rs`, the overlay at present, the input capture filter, and a small adapter crate. With no `mods` folder and no hook setting, the patched runtime behaves as before.

The patches take `palmhook-host` and `palmhook-overlay-d3d12` from this repository as git dependencies at tag `v0.1.0`. That resolves once the repository is public and tagged. Each folder's README shows how to build against a local checkout instead.

Both runtimes are GPL-3.0-or-later, and so are the patches.

## Regenerating a patch

When the host crates change an API the adapters use (`HostInfo`, `install_from_env`, `shutdown`, `capture`, `OverlayTarget`, `ModLayer`), update the adapter in a checkout of the runtime, check it as its README describes, and export it again with `git diff <base> > palmhook-adapter.patch`. Use `git diff`, not `git format-patch`, so no author email ends up in the file.
