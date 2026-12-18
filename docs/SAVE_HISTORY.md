# DS save history and recovery

## Recover one game

1. Close the game and mount the card on the Mac that holds its history. Open **Profiles**, select the player, then choose **Nintendo DS → DS save history**.
2. Select the game. Compare the on-card file with the dated versions on this Mac. **Save version** keeps a verified copy of current progress. Lens also keeps the destination’s previous copy automatically before a profile sync or a restore replaces it.
3. Choose **Review restore** to check the selected version against the live save. Confirm the player, title, size and short SHA-256 fingerprints. **Cancel** leaves the card unchanged.
4. Choose **Restore this version**. A missing main save can be recreated. If a save already exists, Lens makes a verified copy first. To undo, select the version labelled **Before restore** and review it again.

Choose **Reload history** if the card or save changed while reviewing. If Lens reports an unfinished operation, preserve the recovery files and resolve the interruption before retrying. Do not remove the card until the operation completes.

## Resolve a sync conflict

When both devices have a different main save, the comparison shows each player's name, device, file size, short digest and modification time. Air Sync does not send modification dates, so **Checked by Lens** shows the comparison time on this Mac. Timestamps never decide which copy wins. A tracked pair also reports when Lens last verified matching content, if recorded. Older tracking records acquire this date after a verified sync.

A conflict stays on **Skip this game** until you choose a direction. The selected source remains untouched. The previous destination version is kept on the Mac for both card and Air Sync transfers. Mount the receiving card to restore that version. Syncing profile details alone does not read or archive game saves.

## Scope and safeguards

- This feature manages the main DS `.sav` for one player and game. Extra slots, native 3DS live saves, encrypted archives and Checkpoint backups keep their existing workflows. Ordinary manual copies or moves outside profile sync do not create versions.
- The backend checks the card identity, profile manifest, owner status, ROM header and resolved save location. Console history follows the 3DS identity. Aura Lite uses the volume UUID where available. History for a folder or volume without a UUID may become unavailable after remounting. Renaming a game, changing its header, changing the player ID or moving the ROM can also separate a game from its earlier versions.
- Games must have a unique supported code and be in the card root or a supported DS game folder such as `Games` or `roms/nds`. Conflicting recovery files, alternate save locations, ambiguous game identities, older unbound saves and incompatible file sizes block restoration. A guest with no save can recover one with its matching game identity record.
- A preview verifies the full SHA-256 digest on disk. Applying it checks the chosen version, mount, manifest, current save bytes and identity again. Lens stages and verifies the replacement. It preserves the original through read-back of the promoted copy. If the Mac cannot save the previous version, replacement stops. Hardware loss or an interrupted write can still require recovery. Keep independent backups.
- Local versions are ordinary unencrypted save bytes under the app data folder in `journals/save-history-v1`, separate from the existing transfer backups under `journals/sync`. They persist until removed. Short digests and dates help compare copies. They cannot tell how far a player progressed or authenticate a maliciously rewritten archive.

## Regression checks

From the workbench, run `cargo test --locked --offline -p aura-lens-ops --lib -- console_saves`. From `ui`, run `node tests/save-history.mjs`, `npm run check` and `npm test`. Use disposable player data to confirm end-to-end wireless backup and mounted restore on real hardware before release.
