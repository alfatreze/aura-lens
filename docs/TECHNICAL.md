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
| `aura-lens push <3ds_ip[:5002]> <file_path>` or `aura-lens push-effect <3ds_ip[:5002]> <effect_dir_or_json>` | Enter the temporary key on standard input. Secure Air Sync encrypts games and artwork. Check the console if the final receipt is missing. |

Shared cache & journal paths on macOS match the desktop app (`~/Library/Caches/dev.tau.auralens/downloads` and `~/Library/Application Support/dev.tau.auralens/journals`).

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


## macOS builds and ARM resources

Lens uses one inventory in `packs/PROVENANCE.json` for both channels. The app reads verified bytes exclusively from its installed `Resources/ds` directory. Missing or changed files stop staging. Changing a DS launch preference alone only writes the preference. The CLI expects a sibling `ds` resource directory for Aura Lite operations.

- `scripts/arm-resources.py` checks the tracked resources, notices and production and DEV configuration. `--compare` additionally checks the local console builds.
- After reviewing and building Aura, its bridge, probe and Aura Lite, use `scripts/arm-resources.py --refresh --compare` to replace the tracked binaries and digests. Review the resulting diff. The source roots default to sibling `aura`, `aura-lite` and `aura-core` checkouts. Override these with `AURA_DIR`, `AURA_LITE_DIR` and `AURA_CORE_DIR` if needed. Provide absolute paths for custom Makefile inputs such as `AURA_CORE_DIR`, `LUMEN_DIR` and `ECO_TOOLS`.
- `scripts/build-dev-macos.sh` uses the reviewed snapshots, installs the locked Node dependency set and builds the DEV app with Cargo's locked dependency graph. Add `--rebuild-arm` to rebuild from configured console sources first. Any new ARM build must match the inventory before packaging. The DEV app is ad-hoc signed for local testing.
- `scripts/test-dev-installer.sh` exercises the installer's dry-run checks using a disposable app. To verify a real destination without installing, run `scripts/install-dev-macos.command --dry-run /Applications`. Quit the existing DEV process before updating. The installer retains up to three verified backups under `target`.
- Release packaging is a manual workflow for a protected ref on a trusted macOS signing runner. Preinstall the locked project toolchains and Tauri CLI, configure the `macos-release` environment with `APPLE_SIGNING_IDENTITY` and `NOTARY_PROFILE`, and provision the corresponding Developer ID certificate and notary profile in the runner keychain. The workflow rejects dirty source stamps. It verifies the bundle, signs with hardened runtime, submits to Apple, staples, checks Gatekeeper and stores the signed ZIP as a workflow artifact. Running a DEV build never submits anything.
- Third-party notices ship in `Resources/NOTICE` and `Resources/notices`. Automatic downloads of flashcart packages marked `review-required` are suspended pending provenance review. The separate GPL-3.0 save-size table is fetched on request and verified against its pinned hash. The menu executable is unnecessary.
