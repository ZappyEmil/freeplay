# Building and changing Freeplay

## Build

You need Windows and Rust 1.95 or later. Either

- [rustup](https://rustup.rs) with the Visual Studio build tools, or
- `.\tools\setup.ps1`, which fetches a portable Rust and linker into `.toolchain`, checks them against SHA-256, and changes nothing else on the PC.

```powershell
.\build.ps1                            # target\release\freeplay.exe
.\build.ps1 test                       # everything, on made-up data
.\build.ps1 clippy --all-targets
.\build.ps1 build --profile quick      # seconds instead of a minute, for trying things out
.\build.ps1 run --example shots -- target\shots    # draws every screen to PNG
.\tools\package.ps1                    # dist\freeplay-<version>-windows-x64.zip
```

Dependencies are pinned in `Cargo.lock`. A build of the same commit is not bit for bit identical between toolchains.

## Find your way

| | |
|---|---|
| `src/sys` | Asks Windows. Nothing else does |
| `src/model.rs` | Turns processes into apps, and memory into ledgers that add up |
| `src/fit.rs`, `src/session.rs`, `src/notes.rs` | Draw conclusions |
| `src/scan.rs`, `src/treemap.rs` | Disk |
| `src/live.rs` | The measuring thread |
| `src/act.rs` | **The only file that can change anything outside Freeplay's folder** |
| `src/store.rs` | Freeplay's own files |
| `src/ui`, `src/render.rs`, `src/window.rs` | Screens (egui), a rasteriser on the processor, and the window |
| `src/demo.rs` | A made-up PC, for `--demo`, pictures and tests |

## Rules that keep it honest

1. A new number says whether it is measured, estimated or unknown.
2. Advice names what it costs and what it gives. If the effect cannot be measured, leave the advice out.
3. New side effects go in `act.rs`, behind a confirmation, and are tested on made-up targets.
4. No network, no administrator rights.
5. Every text is written in Norwegian and English, next to each other: `t("Klar", "Ready")`.
6. Tests and pictures use made-up data only.

After changing a dependency, run `node tools/notices.js`. After changing the version or icon, update `assets/freeplay.rc` and the manifest, and run `tools\resource.ps1`.

## Report a problem

Include the Freeplay version, the Windows version and the graphics card. `freeplay.exe --measure out.txt` writes one measurement as text. **It lists the names of the programs you have open**, so read it before you share it.

## Licence

Unless you say otherwise, what you contribute is licensed as MIT OR Apache-2.0, without further terms.
