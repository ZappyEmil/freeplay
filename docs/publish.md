# Making a release

1. Update the version in `Cargo.toml`, `assets/freeplay.rc` and the manifest, run `tools\resource.ps1`, and write what is new in `CHANGELOG.md`.
2. Push to `main` and wait for CI.
3. Push the tag. The workflow makes a **draft** with ZIP, SHA-256 and proof of origin.

   ```powershell
   git tag v0.2.0; git push origin v0.2.0
   ```

4. Download the ZIP from the draft on another PC. Open it with SmartScreen on, and play a real game with it.
5. Publish the draft.

The ZIP from GitHub is built with another linker than the one built locally, so the SHA-256 differs.

## Signing

Without a signature, SmartScreen warns until enough people have used that exact file. A certificate costs money or an application. [SignPath Foundation](https://signpath.org) signs open source for free.
