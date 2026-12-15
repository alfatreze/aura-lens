<div align="center">

# DS Doctor

**A safe, macOS-native desktop app & CLI toolkit for Nintendo 3DS CFW migration, DS flashcarts, DSpico UF2 flashing, and Hydra Switcher setup.**

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-5c8aff.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/Rust-2024%20(forbid%20unsafe)-orange.svg)](#quick-start)
[![Tauri 2 + Svelte 5](https://img.shields.io/badge/UI-Tauri%202%20%2B%20Svelte%205-ff3e00.svg)](#quick-start)

</div>

---

**DS Doctor** inspects what is on your SD card or flashcart, warns you before anything risky can happen, fetches verified upstream releases, streams resumable backups, and installs/configures shells cleanly — without ever deleting your games, saves, or `/Nintendo 3DS` ID0 data.

> **Looking for crate architecture, CLI subcommands, safety invariants, or hardware pack schemas?** See the [**Technical Reference (`docs/TECHNICAL.md`)**](docs/TECHNICAL.md).

---

## Key Capabilities

- **Nintendo 3DS CFW Wizard**: Auto-detects region, console model, EmuNAND/SysNAND splits, Luma3DS, A9LH, and legacy clutter (`menuhax`, `rxTools`, `ReiNAND`) and guides safe upgrades to modern **boot9strap + Luma3DS + GodMode9**.
- **DSpico SD & USB UF2 Flashing**: Fetches `Pico_Loader_DSPICO.zip` and flashes **`DSpico_Hybrid_B9S-1.3_GCD.uf2`** directly onto mounted `RPI-RP2` RP2040 bootloader drives (with `UF2\n` header check + auto-reboot handling).
- **M3 DS Real & Universal Flashcarts**: Stages M3 boot shims (`SYSTEM/g6dsload.*`), **AKMenu-Next**, **Pico-Launcher**, **Wood R4**, **TWiLight Menu++**, and **YSMenu** with **hard brick-risk guards** that refuse YSMenu installs on incompatible clones (`Ace3DS+`, `R4iLS`, `BL2CK`, `M3i Zero G003`, etc.).
- **Built-In Hydra Switcher Manager**: One-click install of [Hydra Switcher](../hydra-switcher/README.md), side-by-side shell/version management, local `.nds` build import (such as [Sakura Infinite](../sakura-infinite/README.md) with themes), and startup hotkey assignment.
- **Resumable Streaming Backups & Integrity**: Atomic temp writes, SHA-256 read-back verification, AppleDouble (`._*`) FAT32 sweeps, and resumable full/essential card backups that refuse to write inside the source card.

---

## Quick Start

### Desktop App (Tauri 2 + Svelte 5)
```bash
npm --prefix ui install
cargo tauri dev
```

### Unified CLI (`ds-doctor`)
Run diagnostics, dry-run plans, flashcart Switcher provisioning, and DSpico UF2 flashing straight from your terminal:
```bash
# Inspect any mounted 3DS, M3DS Real, DSpico SD, or RPI-RP2 volume
cargo run -p ds-doctor-cli -- inspect /Volumes/EIGHT

# Provision Hydra Switcher + Sakura Infinite + AKMenu-Next + Pico-Launcher
cargo run -p ds-doctor-cli -- setup-switcher /Volumes/DSPICO dspico

# Flash DSpico Hybrid UF2 firmware onto RP2040 BOOTSEL drive
cargo run -p ds-doctor-cli -- flash-uf2 /Volumes/RPI-RP2
```

---

## License

Licensed under the **Apache License, Version 2.0** — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
