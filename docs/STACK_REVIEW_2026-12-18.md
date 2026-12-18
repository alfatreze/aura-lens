# Aura DS stack review · 18 December 2026

**Decision — ready for supervised DEV hardware testing.** Keep the public release unchanged until the console update, save isolation and launch checks below pass. A desktop test can verify the bytes sent to the device. Only the running HOME Menu app can confirm the result of the installation.

## Scope and build identity

| Component | Local source in the DEV workspace | Evidence |
| --- | --- | --- |
| Aura Lens | `36c60ccd57c5` on `design/hybrid-workbench` | Rust workspace, interface, support intake, packaging and Mac archive |
| Aura 3DS | `be87736d1ff0` on `feature/ds-direct` | ARM build, host tests, CIA build 4, signed 0.4.0-dev.4 envelope |
| Aura Lite | `0cf64f63e2d5` on `fix/audit` | DS ARM build, host tests and filesystem fault injection |
| Aura Core | `6dfe9d51f4ef` on `fix/audit` | Shared manifest, identity and save logic |
| Lumen | Existing sibling checkout, read only | Host tests against the updated shared headers and Lite handoff review |
| DS bridge, probe and Tau Omega | Existing integrations | Checked handoff code, inventory, artifact hashes and pack compatibility. No upstream edits. |

The Mac archive uses a local ad hoc signature and contains all six verified device artifacts. The Aura update uses the existing DEV signing key. Neither an Apple notarization nor a public release was attempted. No real card, installed application, public feed, main branch or remote repository was changed.

## Findings and fixes

### Highest priority — saves, installations and recovery

| Failure mode | Change | Regression evidence |
| --- | --- | --- |
| Two backups started together could use the same directory. A resumed backup could follow a redirected folder or accept another card at the original path. | Reserve a unique folder, lock the source, validate destination parents, record source identity and recheck before completion. Checkpoints no longer rewrite the entire growing hash list after every file. | Same-second creation, reserved metadata names, symlink, identity substitution and resume tests |
| A profile switch could report failure after changing the active player or leave stale favorites for another player. | Persist the switch before applying the new player. Preserve the previous state on failure, validate identifiers and locks, and prevent stale writes. | Failed write, PIN retry, malformed manifest, player change and favorite tests |
| A save move could bypass an unfinished sync or remove a changed original. A title collision could associate the wrong backup. | Preserve outstanding recovery files, recheck both copies before removal, enforce consistent limits and reject conflicting identities. | Interrupted save transactions, collision cases, changed input and profile ownership fixtures |
| One failed rollback could prevent unrelated saves from being recovered. | Track each rollback failure independently and preserve recovery evidence when a prior file cannot be safely restored. | Disconnect, partial transfer and rollback tests |
| A damaged package with a valid signed header could block a healthy update. Cancellation could re-enter the helper. An existing pending import could be overwritten. | Verify payloads before selecting an inbox, permit confirmed replacement of a damaged Air Sync copy, protect valid packages and pending imports, and strengthen transaction checks. | Tampering, truncation, replay, fallback, title ownership, stale ledger and downgrade tests |
| A reviewed custom launcher could change without its status label changing. DS setup could overwrite a later installer. | Recheck the file hashes and reported native state while holding the volume lock. Apply version and recovery guards to DS setup. Update legacy flat launcher files in place. | Same-label file replacement, changed receipt, later CIA, pending installation and legacy launcher fixtures |
| An invalid homebrew package could replace a working app. | Validate 3DSX section bounds, reject ambiguous entries and recheck the selected source. Improve hardware restrictions and release selection. | Truncated package, ambiguous slug, platform selection and repository change tests |

**Residual risk.** A backup created before source identities were recorded may have only its original path. Confirm the original card before resuming such a backup. Keep independent copies of customized launchers and saves. File promotion and rollback do not guarantee recovery after physical removal or power loss.

### Functional and visual changes

- **Overview and Software** distinguish the running HOME Menu version from older SD files. Lens recognizes the signed update at its actual card filename. Pending, restart and recovery states show the next console step without another copy prompt. A failed comparison has a retry action.
- **Transfers and Air Sync** no longer redirect an unsupported card to another mounted card. A saved queue retains its existing target. Pairing changes clear stale update results. The compact layout keeps the three main actions together and the device list scrolls independently of navigation.
- **Library and Homebrew** handle blank English metadata, repeated publishers, hardware-specific releases and fallback artwork more accurately. Packed grayscale, indexed transparency and 16-bit PNGs are normalized before display.
- **Aura on 3DS** distinguishes matching names and cartridge types, retains history across removal, retries an unreadable inserted card and updates cached storage totals. Failed scans show a warning and partial data instead of sample games. The launcher blocks launches until a healthy rescan.
- **Console controls** keep game actions in the appropriate views, correct scrolling in long grids, restore profile and Memories previews, and remove unavailable patch and save-slot controls. Aura Lite adds a persistent PIN Cancel target and checks the Lumen handoff before requesting its menu.

## Verification

| Area | Result |
| --- | --- |
| Lens Rust | 237 default tests passed, including CLI and Omega pack parity. The subprocess lock test is counted once. |
| Opt-in Lens tests | Six more passed. Five used synthetic card folders with previous launcher files and the extracted resource layout. The encrypted receiver used a local C++ host. Live macOS media discovery was skipped. |
| Frontend | Svelte reported zero errors and warnings. Workbench, session and catalog suites passed. Production-mode DEV bundle built. |
| Visual checks | Dark desktop preview at 1280 × 720, 1140 × 760 and 900 × 620. Inspected overview, software, profiles, library, title details, shortcuts, transfers, unidentified-card choices, Air Sync and settings. Verified destination selection and Escape behavior. Preview art and device data are simulated. |
| Handheld and shared | 29 Aura, 72 Lite, 19 Core and 7 Lumen host tests passed. Additional link, dual-inventory, FatFs fault, signed update and encrypted transfer checks passed. Both handheld launchers compiled for ARM. |
| Diagnostics and delivery | Four private intake and eleven release staging tests passed. Disposable Mac installer checks passed. Verified update identity and signature, archive integrity, extracted app signature, icon and all six embedded artifacts. |

The browser assessment covered the desktop preview. The native handheld visual assessment used renderer code, layout calculations, controller tests and hit targets. No physical display, emulator, live pairing, game launch, public update check, third-party network download or live diagnostics submission was tested. The Mac build reports a large JavaScript chunk and a deprecated Tauri Windows build setting. Neither prevented the ARM64 build.

## Hardware checks before promotion

Use backed-up test media and disposable player data. Begin with ordinary cancellation and recovery checks. Use controlled fault injection for interruptions. Avoid cutting power during a real title import.

1. **Upgrade and recovery.** On original and New 3DS, start from DEV 3. Check card delivery and Air Sync separately. Cancel in the helper, relaunch, approve, then verify the running DEV 4 receipt. Confirm that settings, saves and profile history remain intact. Test the public Wi-Fi asset only after a separate release decision.
2. **Failure handling.** Exercise low space, low battery, Guest Lock, missing Homebrew Launcher wrapper, a damaged inbox alongside a good one and an existing pending import. Confirm every refusal preserves the previous installation and shows a useful next action.
3. **Player isolation.** Launch the same DS title under two profiles, save, return and switch repeatedly. Sync only one save. Verify both file hashes, play statistics, favorites and the unsynced player's progress after restarting Aura and Lite.
4. **Launch routes.** Test console SD, Slot-1, flashcart and Lumen return. Verify the bridge restores the previous bootstrap configuration. Insert and remove both DS and 3DS cartridges. Confirm game type, art, selected title and history.
5. **Visual acceptance.** Test a long library, zero search results, long player names, both screens, PIN cancellation, touch edges and button combinations. Check the Mac app on light and dark appearances with a real card reader and an external SSD.
6. **Recovery and privacy.** Interrupt a disposable transfer, reconnect, inspect both saves and restore a verified backup. Preview a support report before submission and check that pairing secrets, filenames and personal identifiers are absent.

## Recommended next investments

| Priority | Proposal | First usable milestone |
| --- | --- | --- |
| 1 | Save history and recovery | Show both conflicting copies, player, device, last verified sync and timestamp. Preview a selective restore and keep the previous save until verification. |
| 2 | Shared installation history | Record package hash, source, delivery route and last confirmed running build. Reconcile SD, Air Sync and the console after a disconnect. Offer only the next unfinished step. |
| 3 | Compatibility before transfer | Show separate answers for whether a game can be copied, can launch on this system and which save location it will use. Back homebrew decisions with a signed, hash-specific compatibility manifest. |
| 4 | Handheld visual regression tests | Capture deterministic scenes at 400 × 240 and 320 × 240 and validate touch regions. Include empty, dense, long-name, recovery and PIN states. |
| 5 | Storage and artwork management | Show cache size by source, preserve user artwork, selectively refresh failed assets and set a storage budget. Measure startup before splitting the desktop bundle. |

## Local artifacts

- Mac archive under `target/release/bundle/Aura-Lens-DEV-review-macOS-arm64.zip` with SHA-256 `bd394eba07cf72fd6c82e53d617478c61283e72f32ff68780f21357265d23257`.
- Console package under `packs/ds/Aura.aup` with SHA-256 `6daf7635f9c6c30f2381a52904a8c30e3b42bb8bfa39b0e1b9c7135eb9ca05f6`. Use the matching Lens DEV bundle for delivery.
