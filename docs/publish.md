# Publishing

The repository starts out private, so that CI can be put right before anyone sees it.

1. Choose a licence: [licence-options.md](licence-options.md).
2. Make it public. This cannot really be taken back.

   ```powershell
   gh repo edit ZappyEmil/freeplay --visibility public --accept-visibility-change-consequences
   ```

3. Push the tag. The workflow makes a **draft** with ZIP, SHA-256 and proof of origin. The proof needs a public repository.

   ```powershell
   git tag v0.2.0; git push origin v0.2.0
   ```

4. Download the ZIP from the draft on another PC. Open it with SmartScreen on, and play a real game with it.
5. Publish the draft.

The ZIP from GitHub is built with another linker than the one built locally, so the SHA-256 differs.

## Signing

Without a signature, SmartScreen warns until enough people have used that exact file. A certificate costs money or an application. [SignPath Foundation](https://signpath.org) signs open source for free, but requires an open source licence. Decide after the first release.
