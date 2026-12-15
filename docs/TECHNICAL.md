# Aura Lens — Technical Documentation

For product overview and quick start, see [`../README.md`](../README.md).

---

## Workspace Architecture

Aura Lens enforces `#![forbid(unsafe_code)]` across every Rust crate and separates pure logic, host I/O, CLI, and Tauri IPC cleanly so core capabilities can also be reused by external hosts:

```text
aura-lens/
├── crates/
│   ├── aura-lens-core/        # Pure inspection, migration planning, brick guards, Switcher schema & INI logic
│   ├── aura-lens-ops/         # Host I/O: GitHub/mirror fetch + SHA-256 cache, journaled executor, volumes, Lumen deploy
│   └── aura-lens-cli/         # Standalone CLI (inspect, plan, setup-switcher, flash-uf2) with ZERO Tauri dependency
├── packs/
│   ├── lumen/                 # Embedded LUMEN_SWITCHER.nds binary
│   ├── dspico.json            # DSpico SD + RP2040 UF2 hardware & stack manifest
│   ├── m3ds_real.json         # M3 DS Real / M3i Zero hardware & stack manifest
│   ├── nintendo_3ds_luma.json # 3DS region / CFW / Luma3DS pack manifest
│   └── universal_ds_flashcarts.json
├── src-tauri/                 # Thin Tauri 2 desktop IPC layer delegating to aura-lens-core + aura-lens-ops
└── ui/                        # Svelte 5 + Vite 6 + TypeScript frontend
```

---

## CLI Reference (`aura-lens-cli`)

| Command | Description |
| :--- | :--- |
| `aura-lens inspect <card_path> [--json]` | Inspects 3DS CFW, flashcart kernel, RP2040 `INFO_UF2.TXT`, and Lumen Switcher status/warnings |
| `aura-lens plan <card_path> --phase <phase1\|phase2\|phase3\|update-luma> [--boots-to-home-menu] [--firmware <ver>] [--cleanup] [--json]` | Prints a deterministic dry-run migration plan |
| `aura-lens setup-switcher <card_path> <dspico\|m3ds>` | Idempotently installs Lumen, target Pico-Loader, M3 shims (for `m3ds`), Aura Lite + themes, AKMenu-Next, and Pico-Launcher |
| `aura-lens flash-uf2 <uf2_volume>` | Fetches/verifies `DSpico_Hybrid_B9S-1.3_GCD.uf2`, validates `UF2\n` header, and flashes `RPI-RP2` |
| `aura-lens push <3ds_ip[:5000]> <file_path> [--keep-cia]` | Streams a framed `AURA` v1 packet (20-byte header + CRC-32) over Wi-Fi directly to Aura on 3DS |

Shared cache & journal paths on macOS match the desktop app (`~/Library/Caches/dev.tau.dsdoctor/downloads` and `~/Library/Application Support/dev.tau.dsdoctor/journals`).

---

## Safety & Verification Invariants

- **Protected Paths (`verify.rs`)**: Blocks destructive writes or deletions targeting `/roms`, `/Nintendo 3DS`, `.nds`/`.3ds`/`.sav`/BIOS dumps, or backup destinations inside the source card.
- **Clone Brick Protection**: `is_ysmenu_brick_risk()` blocks YSMenu operations on known brick-prone flashcart families.
- **Atomic Critical Writes vs Fast Batch Extraction**: Critical bootloaders (`_picoboot.nds`, `boot.nds`, `_switcher/config.json`) use temp-file + `sync_all()` + atomic rename + SHA-256 verification; multi-hundred-file theme/font extractions bypass per-file `fsync` to remain fast on older FAT32 microSD cards, followed by AppleDouble (`._*`) cleanup.
- **Backward-Compatible Switcher Detection**: `contains_switcher_marker()` matches `"LUMEN SWITCHER"`, legacy `"HYDRA SWITCHER"`, and `"DS MULTI-SHELL SWITCHER"` (case-insensitive).

---

## Building & Testing

```bash
# Run all unit tests across aura-lens-core, aura-lens-ops, aura-lens-cli, and src-tauri
cargo test --workspace

# Verify Svelte UI types and production bundle
npm --prefix ui install
npm --prefix ui run check
npm --prefix ui run build
```

---

## Licensing

Licensed under the **Apache License, Version 2.0** ([`LICENSE`](../LICENSE), [`NOTICE`](../NOTICE)).
