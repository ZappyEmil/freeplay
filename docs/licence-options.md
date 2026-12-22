# Choosing a licence

No licence is chosen. Without one, others may read the code on GitHub, but not use, change or pass it on. The owner decides. All the libraries can be combined with each of these.

| | Others may | Fits when |
|---|---|---|
| **MIT OR Apache-2.0** (suggested) | Do nearly anything, also in closed products, as long as the notice follows along. Apache-2.0 adds a patent grant | You want it used and improved, and do not mind closed copies. The custom in Rust |
| **GPL-3.0-or-later** | The same, but whoever passes on a changed version must share the source | You do not want closed "optimizers" built on it |
| **MPL-2.0** | Mix it with closed code, but changes to these files must be shared | A middle way |
| **None** | Read | You are not ready to decide. People cannot contribute safely |

The name and the icon are not covered by any of these. Say so in the README if others should not use them for their versions.

To carry out the choice: add `LICENSE` (or `LICENSE-MIT` and `LICENSE-APACHE`), set `license` in `Cargo.toml`, and replace the section in the READMEs. `tools/package.ps1` puts `LICENSE` in the ZIP.
