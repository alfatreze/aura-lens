# Game compatibility in Aura Lens

## Reading a review

A row can be **Ready to copy** even if playing it will require more setup. Expand **Launch** and **Save** for the reason and the expected default save path. Library details repeat this check for a DS game on a connected card. The local check works independently of artwork and online metadata.

| Destination or file | Launch check | Save information |
| --- | --- | --- |
| 3DS console SD, DS game | Checks the game header, path, boot file, bootstrap structure, verified save-size table, recovery files and Slot-1 preference. Confirm the installed bridge in Aura. | Shows the saved active player and default slot where the path is safe to resolve. |
| Flashcart with verified Aura Lite | Identifies the bundled build at the root or in a configured switcher entry. Choose Aura Lite on the flashcart to use these settings. | Uses the flashcart's own player and save paths. Copying a game does not sync saves. |
| Other flashcart menu or unrecognized build | Check the active menu and game folders. | The menu controls saves. Lens leaves the player and location unknown. |
| Air Sync | Checks the local game header. Confirm the runtime and bridge on the receiving 3DS. | Confirm the player and slot on the receiver. Lens never substitutes another mounted card. |
| DSi-only title or homebrew marker | Aura's direct DS game launcher does not accept these headers. Check another compatible launcher. | The launcher or homebrew controls save storage. |
| 3DS CIA | Delivery only copies an installer. Check model support and confirm installation on the 3DS. | The system manages encrypted saves. A package alone cannot establish the installed title's save state. |

## If the save needs attention

- Check **Profiles** before playing if a profile is unreadable, a backup or partial write remains, or a secondary player's ROM binding conflicts.
- An existing owner save in a separate `saves/` directory may need importing. A secondary player's older save may need migration in Aura.
- A game with no default save needs a known size in Aura's DS save table. Review **Software → DS game support** when this table is unavailable.
- The player shown is the saved selection at review time. An absent profile manifest uses the default owner only when no recovery files are present. Check the player and slot on the device before playing. Choosing another slot or player can change the path.
- After changing DS setup, review the games again. Reopen Library details after changing profiles or reconnecting a card.

## Scope and regression checks

The assessment reads metadata and headers without writing to the card. It never authorizes transfers, creates a save, repairs files or certifies that a game runs. The queue retains its independent validation, review identity, free-space and transfer integrity checks. A file's presence and length cannot establish save integrity.

Run from the workbench root.

```sh
cargo test --locked --offline -p aura-lens-ops --lib -- batch:: ds_support::
cd ui
npm run check
node tests/workbench.mjs
```

The automated fixtures cover card and Air Sync review, unknown menus, verified Aura Lite, package staging, unsupported launch headers, owner and secondary saves, recovery and conflicting metadata. The ignored mounted-console test requires physical hardware. Confirming a bridge installation, testing actual boot, changing slots and checking saves after play also require a console.
