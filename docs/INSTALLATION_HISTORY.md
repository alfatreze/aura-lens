# Installation history in Lens DEV 5

Open **Air Sync → Installation history** or **Software → Update Centre → Installation history**. Choose a device to filter the history. The short identifier distinguishes devices on this Mac. The details show the digest of the package, file or observed installer. The Aura package also carries a digest of its CIA payload.

## What each record establishes

- **Copied** means Lens completed a file copy, launcher installation or setup step. Check the game's launch and save guidance separately.
- **Delivered** means the update or installer reached the destination. A CIA still needs console approval. A versioned copy of Aura on the SD card alone cannot confirm the HOME Menu version.
- **Restart required** follows confirmation by the updater. **Running build confirmed** means the console reported the build via Air Sync or its last successful HOME Menu launch receipt. This is a historical observation. Earlier helpers may supply only a build number. A matching build alone cannot identify the exact installer.
- **Delivery uncertain** means the last acknowledgement was lost. Pair again with Aura DEV 5 or later, or reconnect the SD card. **Matching receipt** means the last stored digest and file type match on that device. The receipt could be from an earlier copy. Check the destination before acknowledging the pending transfer.
- **Check installation** means the installer reported an interrupted operation. Follow recovery guidance on the 3DS. History never authorizes or retries a write. It never dismisses a pending recovery marker.

## Scope and privacy

Records start with this version of Lens. They cover Aura updates, reviewed game transfers, CIA and NDS sends, homebrew, Lumen and launcher installs, and packages from successful guided setups. They exclude theme and artwork transfers. Activity outside Lens is limited to the console receipts it can read.

The Mac retains up to 250 records in the app data folder under `journals/software-history-v1.json`. These include file or project names, versions, dates, hashes and a pseudonymous device identifier. No full paths, raw console identifiers, pairing keys or network addresses are recorded there. Unidentified or manually entered Air Sync sessions may be unassigned. Shared pairing binds a device in memory for up to 15 minutes. Choosing **Clear local history** clears all devices on this Mac. The console keeps the most recent receipt and may be detected again.

Aura DEV 5 saves one verified push digest and one installer receipt under `_aura/update`. The latter requires a DEV 5 or later helper. Operation 12 in an authenticated session reads only these fixed records. SD receipts are observations and do not replace signature or hash validation.

## Checks

Use the Rust installation tests, UI installation tests and the encrypted host receiver test. On a disposable card, confirm first delivery, a lost final response, a repeated identical file, and a different console. Approve an Aura update and verify the next boot. Ensure a pending recovery prompt survives until explicitly acknowledged.
