# Publishing

Nothing here has been done. It needs a yes from the owner.

1. Choose a licence: [licence-options.md](licence-options.md).
2. Create the repository and push. This makes the code public.

   ```powershell
   git switch main; git merge --ff-only v2
   gh repo create ZappyEmil/spillrom --public --source . --push --description "Is there room for the game?"
   ```

3. Wait for CI. It has never run, so expect to adjust it.
4. Push the tag. The workflow makes a **draft** with ZIP, SHA-256 and proof of origin.

   ```powershell
   git tag v0.2.0; git push origin v0.2.0
   ```

5. Download the ZIP from the draft on another PC. Open it with SmartScreen on, and play a real game with it.
6. Publish the draft.

The ZIP from GitHub is built with another linker than the one built locally, so the SHA-256 differs.

## Signing

Without a signature, SmartScreen warns until enough people have used that exact file. A certificate costs money or an application. [SignPath Foundation](https://signpath.org) signs open source for free, but requires an open source licence. Decide after the first release.
