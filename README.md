<div align="center">

# Aura Lens

**A safe, macOS-native desktop app & CLI toolkit for Nintendo 3DS CFW migration, DS flashcarts, DSpico UF2 flashing, and Lumen Switcher setup.**

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-5c8aff.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/Rust-2024%20(forbid%20unsafe)-orange.svg)](#quick-start)
[![Tauri 2 + Svelte 5](https://img.shields.io/badge/UI-Tauri%202%20%2B%20Svelte%205-ff3e00.svg)](#quick-start)

</div>

---

**Aura Lens** inspects what is on your SD card or flashcart, warns you before anything risky can happen, fetches verified upstream releases, streams resumable backups, and installs/configures shells cleanly — without ever deleting your games, saves, or `/Nintendo 3DS` ID0 data.

> **Looking for crate architecture, CLI subcommands, safety invariants, or hardware pack schemas?** See the [**Technical Reference (`docs/TECHNICAL.md`)**](docs/TECHNICAL.md).

---

## Key Capabilities

- **Nintendo 3DS CFW Wizard**: Auto-detects region, console model, EmuNAND/SysNAND splits, Luma3DS, A9LH, and legacy clutter (`menuhax`, `rxTools`, `ReiNAND`) and guides safe upgrades to modern **boot9strap + Luma3DS + GodMode9**.
- **DSpico SD & USB UF2 Flashing**: Fetches `Pico_Loader_DSPICO.zip` and flashes **`DSpico_Hybrid_B9S-1.3_GCD.uf2`** directly onto mounted `RPI-RP2` RP2040 bootloader drives (with `UF2\n` header check + auto-reboot handling).
- **M3 DS Real & Universal Flashcarts**: Stages M3 boot shims (`SYSTEM/g6dsload.*`), **AKMenu-Next**, **Pico-Launcher**, **Wood R4**, **TWiLight Menu++**, and **YSMenu** with **hard brick-risk guards** that refuse YSMenu installs on incompatible clones (`Ace3DS+`, `R4iLS`, `BL2CK`, `M3i Zero G003`, etc.).
- **Aura Preferred & Built-In Lumen Switcher**: Highlights **[Aura](https://github.com/alfatreze/aura)** (3DS) and **[Aura Lite](https://github.com/alfatreze/aura-lite)** (DS) as signature Aura setups with one-click verified SD staging (`/3ds/Aura/Aura.3dsx`, `/cias/Aura.cia`, `/_aura/AURA_TWL_BRIDGE.nds`) plus [Lumen](https://github.com/alfatreze/lumen) side-by-side shell switching.
- **Resumable Streaming Backups & Integrity**: Atomic temp writes, SHA-256 read-back verification, AppleDouble (`._*`) FAT32 sweeps, and resumable full/essential card backups that refuse to write inside the source card.
- **Authenticated Wireless Push v2 (`aura-lens discover` / `push`)**: UDP LAN discovery (`5001`), 6-digit pairing code + `HMAC-SHA256` handshake, Tap-to-Accept confirmation on [Aura](https://github.com/alfatreze/aura), and SHA-256 payload verification (`.cia`, `.nds`, `.json` themes, `.bmp` covers up to `4 GiB − 1`).

---

## Capability & Verification Status Matrix

### Integrated & Host-Verified (Hardware Pending)

| Capability | Verification Basis |
| :--- | :--- |
| **CFW / Flashcart Inspection** | Pure host-side inspection tests covering 3DS Luma3DS, A9LH, EmuNAND, M3DS Real, DSpico SD/UF2, and universal flashcart markers |
| **Plan Execution with Physical Symlink Containment + Rollback Intent** | Executor tests verifying `plan_id` / summary consistency, physical symlink escape rejection, protected-path guards, and rollback intent journaling |
| **Dual-Target Artwork Compilation with Selective Retry** | Synthetic PNG compilation to DS BMP and 3DS T3X/manifest with `.bak` preservation and selective retry on partial target failure |
| **Save Export Preservation + Provenance** | Export tests verifying relative-path preservation, hidden save-state retention, junk inventorying, and conflict refusal |
| **Push v2 CSPRNG + Authenticated ACK** | Wire-vector parity and loopback TCP tests verifying CSPRNG nonces, `HMAC-SHA256` pairing/ACK verification, and tampered-ACK rejection |
| **Profile & Quarantine Tools** | Golden parity tests for `FNV32`/save-tree digests, UTF-8 profile clamping, v2 `.meta.json` writes, live-owner deletion guards, and quarantine reconciliation |
| **Embedded Lumen SHA Verification** | Deterministic verification of embedded `packs/lumen/LUMEN_SWITCHER.nds` against `packs/lumen/manifest.json` and [`packs/PROVENANCE.json`](packs/PROVENANCE.json) |

### External User Downloads

- **Upstream CFW & Flashcart Archives**: User-initiated downloads from allowlisted HTTPS hosts (`api.github.com`, `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`, `raw.githubusercontent.com`, `archive.flashcarts.net`, `mirrors.flashcarts.net`), verified against curated SHA-256 / size metadata and companion `.sha256` sidecars at download and cache read time. Full origin, license, GPL source obligation, and review flags are maintained in [`packs/PROVENANCE.json`](packs/PROVENANCE.json).

### Pending Real-Hardware Gates

- **Live UF2 Flash Auto-Eject Cycle**: End-to-end `RPI-RP2` RP2040 USB bootloader write and hardware auto-eject/reboot cycle on physical DSpico hardware.
- **Real microSD Card Write / Eject Cycles**: Multi-file FAT32 extraction, volume write locking, and clean OS eject cycles on physical microSD media.
- **Physical 3DS Push v2 Reception & CIA Installation**: End-to-end LAN UDP discovery, Tap-to-Accept pairing on a physical Nintendo 3DS running Aura, and on-device `.cia` installation.

---

## Quick Start

### Desktop App (Tauri 2 + Svelte 5)
```bash
npm --prefix ui install
cargo tauri dev
```

### Unified CLI (`aura-lens`)
Run diagnostics, dry-run plans, flashcart Switcher provisioning, and DSpico UF2 flashing straight from your terminal:
```bash
# Inspect any mounted 3DS, M3DS Real, DSpico SD, or RPI-RP2 volume
cargo run -p aura-lens-cli -- inspect /Volumes/EIGHT

# Provision Lumen Switcher + Aura Lite + AKMenu-Next + Pico-Launcher
cargo run -p aura-lens-cli -- setup-switcher /Volumes/DSPICO dspico

# Flash DSpico Hybrid UF2 firmware onto RP2040 BOOTSEL drive
cargo run -p aura-lens-cli -- flash-uf2 /Volumes/RPI-RP2

# Discover open Aura 3DS Receive sheets on LAN, then push using its 6-digit Pairing Code
cargo run -p aura-lens-cli -- discover
cargo run -p aura-lens-cli -- push 192.168.1.42 ./Game.cia --code 482910
```

---

## License

Licensed under the **Apache License, Version 2.0** — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
