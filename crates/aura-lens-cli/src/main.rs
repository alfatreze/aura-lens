#![forbid(unsafe_code)]

use aura_lens_core::{
    BootHotkey, BootWithoutSdResult, ConsoleCheckInput, ConsoleModel, DeviceTarget,
    MigrationPhaseId, Region, ResolvedArtifact, ShellFamily, build_migration_plan, inspect_card,
    inspect_card_for_target, inspect_pico_loaders, inspect_profiles, inspect_switcher,
    list_save_backups,
};
use aura_lens_ops::{
    artwork, executor, github, health, loaders, memories, playcard, profiles, push, switcher,
};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

fn print_help() {
    println!(
        "\
aura-lens — Nintendo 3DS & DS flashcart inspector, planner, Lumen deployer, and UF2 flasher

USAGE:
  aura-lens inspect <card_path> [--json]
  aura-lens plan <card_path> --phase <phase1|phase2|phase3|update-luma> [--boots-to-home-menu] [--firmware <ver>] [--cleanup] [--json]
  aura-lens setup-switcher <card_path> <dspico|m3ds>
  aura-lens loaders <card_path> [--switch <id>] [--json]
  aura-lens flash-uf2 <uf2_volume>
  aura-lens discover
  aura-lens push <3ds_ip[:5000]> <file_path> --code <6-digits>
  aura-lens push-effect <3ds_ip[:5000]> <effect_dir_or_json> --code <6-digits>
  aura-lens health <card_path> [--sweep] [--json]
  aura-lens saves <card_path> [--json]
  aura-lens compile-art <card_path> --code <GAMEID> --front <png_or_https_url> [--spine <path>] [--back <path>]
  aura-lens memories <card_path> [--pull <dest_dir>] [--json]
  aura-lens playcard <card_path> --out <card.png>
  aura-lens profiles <card_path> [--create <name>] [--json]
  aura-lens --help
"
    );
}

fn shared_app_dirs() -> Result<(PathBuf, PathBuf), String> {
    let home = env::var_os("HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.parent().is_some())
        .ok_or("Set HOME to use your private Aura Lens cache and journals.")?;
    let cache_dir = home.join("Library/Caches/dev.tau.auralens/downloads");
    let journal_dir = home.join("Library/Application Support/dev.tau.auralens/journals");

    fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("Failed creating cache dir {}: {e}", cache_dir.display()))?;
    fs::create_dir_all(&journal_dir)
        .map_err(|e| format!("Failed creating journal dir {}: {e}", journal_dir.display()))?;
    Ok((cache_dir, journal_dir))
}

fn default_sakura_settings_json() -> &'static str {
    r#"{
  "language": "english",
  "theme": "sakura",
  "lastUsedFilePath": "/roms/nds",
  "romBrowserLayout": "HorizontalIconGrid",
  "romBrowserSortMode": "NameAscending",
  "gridRows": 3,
  "cleanFilenames": true,
  "showCalendar": true,
  "uiSoundsEnabled": true,
  "bgmEnabled": true
}
"#
}

async fn run_setup_switcher(
    cache_dir: &Path,
    card_path: &Path,
    target_arg: &str,
) -> Result<(), String> {
    let target = match target_arg {
        "dspico" => DeviceTarget::DspicoSd,
        "m3ds" => DeviceTarget::M3dsReal,
        other => {
            return Err(format!(
                "Unsupported target '{other}' (expected 'dspico' or 'm3ds')"
            ));
        }
    };

    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundle = executable.parent().ok_or("Missing executable directory.")?.join("ds");
    switcher::install_switcher_bootloader(cache_dir, card_path, target, true).await?;
    let has_shell = |family: ShellFamily| -> bool {
        inspect_switcher(card_path, target)
            .map(|st| st.shells.iter().any(|sh| sh.entry.family == family && sh.file_exists))
            .unwrap_or(false)
    };
    if !has_shell(ShellFamily::AuraLite) {
        switcher::add_community_shell(
            &bundle,
            cache_dir,
            card_path,
            target,
            "aura_lite".into(),
            Some("1.0.0".into()),
            BootHotkey::None,
            true,
        )
        .await?;
    }
    if !has_shell(ShellFamily::AkmenuNext) {
        switcher::add_community_shell(
            &bundle,
            cache_dir,
            card_path,
            target,
            "akmenu_next".into(),
            None,
            BootHotkey::A,
            false,
        )
        .await?;
    }
    if !has_shell(ShellFamily::PicoLauncher) {
        switcher::add_community_shell(
            &bundle,
            cache_dir,
            card_path,
            target,
            "pico_launcher".into(),
            None,
            BootHotkey::R,
            false,
        )
        .await?;
    }

    fs::create_dir_all(card_path.join("roms/nds"))
        .map_err(|e| format!("Failed creating roms/nds directory: {e}"))?;

    let settings_path = card_path.join("_pico/settings.json");
    if !settings_path.is_file() {
        fs::write(&settings_path, default_sakura_settings_json())
            .map_err(|e| format!("Failed writing default _pico/settings.json: {e}"))?;
    }

    let status = inspect_switcher(card_path, target).map_err(|e| e.message)?;
    println!(
        "Lumen Switcher: installed={} (/{}), pico_loader={}, default={:?}, shells={}",
        status.switcher_installed,
        status.boot_entry_rel_path,
        status.has_pico_loader_runtime,
        status.config.default_id,
        status.shells.len()
    );
    for sh in &status.shells {
        println!(
            "  - {} ({}) [{}] default={} exists={}",
            sh.entry.name, sh.entry.version, sh.entry.id, sh.is_default, sh.file_exists
        );
    }
    for w in &status.warnings {
        println!("  warning: {w}");
    }
    Ok(())
}

async fn run_flash_uf2(
    cache_dir: &Path,
    journal_dir: &Path,
    uf2_volume: &Path,
) -> Result<(), String> {
    if !uf2_volume.join("INFO_UF2.TXT").is_file() {
        return Err(format!(
            "INFO_UF2.TXT not found on {} — DSpico must be in BOOTSEL (RPI-RP2) mode.",
            uf2_volume.display()
        ));
    }

    let report = inspect_card_for_target(uf2_volume, Some(DeviceTarget::DspicoUf2))
        .map_err(|e| e.message)?;
    let upstream = github::check_and_fetch_upstream_for_target(
        cache_dir,
        DeviceTarget::DspicoUf2,
        Some(MigrationPhaseId::DspicoUf2Flash),
        Region::Unknown,
        ConsoleModel::Unknown,
        None,
    )
    .await?;

    let plan = build_migration_plan(
        &report,
        &ConsoleCheckInput::default(),
        MigrationPhaseId::DspicoUf2Flash,
        &upstream.artifacts,
        false,
    )
    .map_err(|e| e.message)?;

    let exec_report = executor::execute_plan(
        uf2_volume,
        &plan,
        &upstream.artifacts,
        cache_dir,
        journal_dir,
        executor::ExecuteConfirmation {
            confirm_writes: true,
            confirm_deletes: false,
        },
        |_| {},
    )?;

    for rec in &exec_report.records {
        println!(
            "[{}] {} (sha256={:?}) -> {}",
            serde_json::to_string(&rec.status).unwrap_or_else(|_| "\"?\"".into()),
            rec.label,
            rec.verified_sha256,
            rec.detail
        );
    }
    for w in &exec_report.warnings {
        println!("warning: {w}");
    }
    Ok(())
}

fn preview_artifacts() -> BTreeMap<String, ResolvedArtifact> {
    let mut map = BTreeMap::new();
    for (id, file) in [
        ("soundhax", "soundhax.m4a"),
        ("otherapp", "otherapp.bin"),
        ("safeb9sinstaller", "SafeB9SInstaller.zip"),
        ("boot9strap", "boot9strap.zip"),
        ("luma3ds", "Luma3DS.zip"),
        ("godmode9", "GodMode9.zip"),
        ("finalize", "x_finalize_helper.firm"),
        ("finalize_romfs", "finalize.romfs"),
    ] {
        map.insert(
            id.into(),
            ResolvedArtifact {
                id: id.into(),
                version_tag: "dry-run-preview".into(),
                filename: file.into(),
                sha256: "dry-run".into(),
                size_bytes: 0,
                download_url: String::new(),
            },
        );
    }
    map
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }

    let json = args.iter().any(|a| a == "--json");
    match args[0].as_str() {
        "inspect" => {
            let Some(path) = args.get(1) else {
                eprintln!("Missing <card_path>");
                process::exit(2);
            };
            match inspect_card(Path::new(path)) {
                Ok(report) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&report).unwrap());
                    } else {
                        println!("Card: {}", report.card_path);
                        println!("CFW: {:?}", report.cfw);
                        println!("Region: {:?}, Model: {:?}", report.region, report.model);
                        println!("EmuNAND split: {}", report.has_emunand_split);
                        println!("Target: {:?}", report.detected_target);
                        println!("Recommended track: {:?}", report.recommended_track);
                        println!("Summary: {}", report.summary);
                        if let Ok(sw) = inspect_switcher(Path::new(path), report.detected_target)
                            && (sw.switcher_installed || !sw.shells.is_empty())
                        {
                            println!(
                                "Lumen Switcher: installed={} (/{}), pico_loader={}, default={:?}, shells={}",
                                sw.switcher_installed,
                                sw.boot_entry_rel_path,
                                sw.has_pico_loader_runtime,
                                sw.config.default_id,
                                sw.shells.len()
                            );
                            for w in &sw.warnings {
                                println!("  warning: {w}");
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "plan" => {
            let Some(path) = args.get(1) else {
                eprintln!("Missing <card_path>");
                process::exit(2);
            };
            let mut phase = MigrationPhaseId::Phase1InstallB9s;
            let mut check = ConsoleCheckInput::default();
            let mut cleanup = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--phase" => {
                        i += 1;
                        let val = args.get(i).map(String::as_str).unwrap_or("");
                        phase = match val {
                            "phase1" => MigrationPhaseId::Phase1InstallB9s,
                            "phase2" => MigrationPhaseId::Phase2MoveEmuNand,
                            "phase3" => MigrationPhaseId::Phase3FinalizeAndCleanup,
                            "update-luma" => MigrationPhaseId::UpdateLumaOnly,
                            _ => {
                                eprintln!("Unknown phase '{val}'");
                                process::exit(2);
                            }
                        };
                    }
                    "--boots-to-home-menu" => {
                        check.boot_without_sd = BootWithoutSdResult::BootsToHomeMenu;
                    }
                    "--firmware" => {
                        i += 1;
                        check.firmware_version = args.get(i).cloned();
                    }
                    "--cleanup" => cleanup = true,
                    "--json" => {}
                    other => {
                        eprintln!("Unknown option '{other}'");
                        process::exit(2);
                    }
                }
                i += 1;
            }
            let report = match inspect_card(Path::new(path)) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            };
            match build_migration_plan(&report, &check, phase, &preview_artifacts(), cleanup) {
                Ok(plan) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&plan).unwrap());
                    } else {
                        println!("Dry-run plan {} ({})", plan.plan_id, plan.title);
                        for op in &plan.operations {
                            println!("  - {:?}", op);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "setup-switcher" => {
            let (Some(card_arg), Some(target_arg)) = (args.get(1), args.get(2)) else {
                print_help();
                process::exit(2);
            };
            let (cache_dir, _) = shared_app_dirs().unwrap_or_else(|e| {
                eprintln!("Error: {e}");
                process::exit(1);
            });
            let rt = tokio::runtime::Runtime::new().unwrap_or_else(|e| {
                eprintln!("Failed starting async runtime: {e}");
                process::exit(1);
            });
            if let Err(e) = rt.block_on(run_setup_switcher(
                &cache_dir,
                Path::new(card_arg),
                target_arg,
            )) {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
        "flash-uf2" => {
            let Some(vol_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let (cache_dir, journal_dir) = shared_app_dirs().unwrap_or_else(|e| {
                eprintln!("Error: {e}");
                process::exit(1);
            });
            let rt = tokio::runtime::Runtime::new().unwrap_or_else(|e| {
                eprintln!("Failed starting async runtime: {e}");
                process::exit(1);
            });
            if let Err(e) = rt.block_on(run_flash_uf2(
                &cache_dir,
                &journal_dir,
                Path::new(vol_arg),
            )) {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
        "discover" => {
            match push::discover_3ds_receivers(std::time::Duration::from_millis(1200)) {
                Ok(found) if found.is_empty() => {
                    println!("No open Aura 3DS Receive sheets responded on UDP 5001.");
                }
                Ok(found) => {
                    for d in found {
                        println!("{}:{} ({})", d.ip, d.tcp_port, d.model);
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "push" => {
            let (Some(host_arg), Some(file_arg)) = (args.get(1), args.get(2)) else {
                print_help();
                process::exit(2);
            };
            let code_arg = args
                .windows(2)
                .find(|w| w[0] == "--code")
                .map(|w| w[1].as_str())
                .unwrap_or("");
            if !push::is_valid_pairing_code(code_arg) {
                eprintln!("Error: Missing or invalid --code <6-digits> shown on the 3DS Receive sheet.");
                process::exit(2);
            }
            match push::push_file_to_3ds(host_arg, code_arg, Path::new(file_arg), |done, total| {
                if done == total {
                    println!("Uploaded {done}/{total} bytes — verifying SHA-256 on Aura 3DS...");
                }
            }) {
                Ok(rep) => {
                    println!(
                        "Pushed {} ({:?}, {} bytes, sha256={}) -> {} [{}]",
                        rep.filename, rep.kind, rep.bytes_sent, rep.sha256_hex, rep.host_port, rep.server_ack
                    );
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "push-effect" => {
            let (Some(host_arg), Some(fx_arg)) = (args.get(1), args.get(2)) else {
                print_help();
                process::exit(2);
            };
            let code_arg = args
                .windows(2)
                .find(|w| w[0] == "--code")
                .map(|w| w[1].as_str())
                .unwrap_or("");
            if !push::is_valid_pairing_code(code_arg) {
                eprintln!("Error: Missing or invalid --code <6-digits> shown on the 3DS Receive sheet.");
                process::exit(2);
            }
            match push::push_effect_pack_v2(host_arg, code_arg, Path::new(fx_arg), |done, total| {
                if done == total {
                    println!("Uploaded {done}/{total} bytes...");
                }
            }) {
                Ok(reps) => {
                    for rep in reps {
                        println!(
                            "Pushed effect asset {} ({:?}, {} bytes) -> {} [{}]",
                            rep.filename, rep.kind, rep.bytes_sent, rep.host_port, rep.server_ack
                        );
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "health" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let do_sweep = args.iter().any(|a| a == "--sweep");
            match health::inspect_card_health(Path::new(card_arg)) {
                Ok(rep) => {
                    if json && !do_sweep {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    } else {
                        println!(
                            "Health {}: fs={} block={:?} fat32_ok={} cluster_ok={} junk={} ({} B)",
                            rep.card_path,
                            rep.filesystem_type,
                            rep.allocation_block_bytes,
                            rep.fat32_ok,
                            rep.cluster_size_ok,
                            rep.apple_double_count,
                            rep.apple_double_bytes
                        );
                        for w in &rep.warnings {
                            println!("  warning: {w}");
                        }
                    }
                    if do_sweep {
                        match health::sweep_apple_double(Path::new(card_arg), false) {
                            Ok(sw) => {
                                if json {
                                    println!("{}", serde_json::to_string_pretty(&sw).unwrap_or_default());
                                } else {
                                    println!(
                                        "Swept {} AppleDouble/DS_Store files ({} bytes reclaimed).",
                                        sw.deleted_count, sw.reclaimed_bytes
                                    );
                                }
                            }
                            Err(e) => {
                                eprintln!("Error sweeping ._* files: {e}");
                                process::exit(1);
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "saves" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let inv = list_save_backups(Path::new(card_arg));
            if json {
                println!("{}", serde_json::to_string_pretty(&inv).unwrap_or_default());
            } else {
                println!(
                    "Save Backups ({} snapshots, {} bytes total):",
                    inv.total_snapshots, inv.total_bytes
                );
                for grp in &inv.groups {
                    println!("  * {} ({:?})", grp.title_label, grp.kind);
                    for snap in &grp.snapshots {
                        println!(
                            "      - {} ({} files, {} B) [{}]",
                            snap.snapshot_name, snap.file_count, snap.total_bytes, snap.rel_path
                        );
                    }
                }
            }
        }
        "compile-art" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let flag_val = |flag: &str| -> Option<String> {
                args.windows(2)
                    .find(|w| w[0] == flag)
                    .map(|w| w[1].clone())
            };
            let (Some(code), Some(front)) = (flag_val("--code"), flag_val("--front")) else {
                eprintln!("Error: compile-art requires --code <GAMEID> and --front <png_or_https_url>");
                process::exit(2);
            };
            let req = artwork::ArtCompileRequest {
                game_code: code,
                front_source: front,
                spine_source: flag_val("--spine"),
                back_source: flag_val("--back"),
                target_filter: None,
            };
            let rt = tokio::runtime::Runtime::new().unwrap_or_else(|e| {
                eprintln!("Failed starting async runtime: {e}");
                process::exit(1);
            });
            match rt.block_on(artwork::compile_dual_target_art(Path::new(card_arg), &req)) {
                Ok(rep) => {
                    println!(
                        "Compiled {} -> DS BMP: {} | 3DS dir: {} (tex3ds={})",
                        rep.game_code, rep.ds_bmp_rel_path, rep.ctr_dir_rel_path, rep.ctr_t3x_compiled
                    );
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "memories" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let pull_dir = args
                .windows(2)
                .find(|w| w[0] == "--pull")
                .map(|w| w[1].clone());
            match memories::list_rosalina_screenshots(Path::new(card_arg)) {
                Ok(gal) => {
                    if json && pull_dir.is_none() {
                        println!("{}", serde_json::to_string_pretty(&gal).unwrap_or_default());
                    } else {
                        println!("Rosalina Memories: {} screenshot pair(s)", gal.pairs.len());
                        for p in &gal.pairs {
                            println!("  - {} (top={:?}, bot={:?})", p.stem, p.top_rel_path, p.bot_rel_path);
                        }
                    }
                    if let Some(dest) = pull_dir {
                        match memories::pull_screenshots_to_mac(Path::new(card_arg), Path::new(&dest)) {
                            Ok(rep) => println!(
                                "Pulled {} pairs ({} PNG files) -> {}",
                                rep.exported_pairs, rep.png_files_written, rep.dest_dir
                            ),
                            Err(e) => {
                                eprintln!("Error pulling screenshots: {e}");
                                process::exit(1);
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "playcard" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let out_png = args
                .windows(2)
                .find(|w| w[0] == "--out")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| "aura-play-card.png".into());
            match playcard::export_library_play_card_png(Path::new(card_arg), Path::new(&out_png)) {
                Ok(rep) => println!(
                    "Exported {}x{} Play Card (theme={}, games={}) -> {}",
                    rep.width, rep.height, rep.theme_id, rep.games_featured, rep.output_png_path
                ),
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "loaders" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let mut switch_id: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--switch" => {
                        i += 1;
                        let Some(val) = args.get(i) else {
                            eprintln!("Error: --switch requires a loader pack <id>");
                            process::exit(2);
                        };
                        switch_id = Some(val.clone());
                    }
                    "--json" => {}
                    other => {
                        eprintln!("Unknown option '{other}'");
                        process::exit(2);
                    }
                }
                i += 1;
            }
            let res = if let Some(pack_id) = switch_id {
                loaders::switch_active_pico_loader(Path::new(card_arg), &pack_id)
            } else {
                inspect_pico_loaders(Path::new(card_arg)).map_err(|e| e.message)
            };
            match res {
                Ok(inv) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&inv).unwrap_or_default());
                    } else {
                        println!(
                            "Pico-Loaders on {}: active_pico={}, active_pack={:?}",
                            inv.card_path, inv.has_active_pico, inv.active_pack_id
                        );
                        if let Some(ref info) = inv.active_bin_info {
                            println!(
                                "  Active Binary: apiVersion={}, entryPoint={}, PLE1={} (safe={}), sizes=({} B / {} B)",
                                info.api_version,
                                info.entry_point_hex,
                                info.has_ple1,
                                info.ple1_safe_entry,
                                info.size_9,
                                info.size_7
                            );
                        }
                        for p in &inv.packs {
                            let tag = if p.active {
                                "[ACTIVE]"
                            } else if p.installed {
                                "[INSTALLED]"
                            } else {
                                "[NOT INSTALLED]"
                            };
                            let rec = if p.recommended { " [RECOMMENDED]" } else { "" };
                            let warn = p
                                .experimental_warning
                                .as_deref()
                                .map(|w| format!(" ({w})"))
                                .unwrap_or_default();
                            println!("  - {} ({}, {:?}) {}{}{}", p.id, p.name, p.family, tag, rec, warn);
                        }
                        for w in &inv.warnings {
                            println!("  warning: {w}");
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        "profiles" => {
            let Some(card_arg) = args.get(1) else {
                print_help();
                process::exit(2);
            };
            let mut create_name: Option<String> = None;
            let mut resolve_dir: Option<String> = None;
            let mut resolve_uid: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--create" => {
                        i += 1;
                        let Some(val) = args.get(i) else {
                            eprintln!("Error: --create requires a profile <name>");
                            process::exit(2);
                        };
                        create_name = Some(val.clone());
                    }
                    "--resolve-quarantine" => {
                        i += 1;
                        let Some(val) = args.get(i) else {
                            eprintln!("Error: --resolve-quarantine requires a <dir_name>");
                            process::exit(2);
                        };
                        resolve_dir = Some(val.clone());
                    }
                    "--uid" => {
                        i += 1;
                        let Some(val) = args.get(i) else {
                            eprintln!("Error: --uid requires a profile <uid8>");
                            process::exit(2);
                        };
                        resolve_uid = Some(val.clone());
                    }
                    "--json" => {}
                    other => {
                        eprintln!("Unknown option '{other}'");
                        process::exit(2);
                    }
                }
                i += 1;
            }
            let res = if let Some(q_dir) = resolve_dir {
                let Some(uid) = resolve_uid else {
                    eprintln!("Error: --resolve-quarantine requires --uid <uid8>");
                    process::exit(2);
                };
                profiles::resolve_quarantined_save(Path::new(card_arg), &q_dir, &uid)
            } else if let Some(name) = create_name {
                let next_avatar = inspect_profiles(Path::new(card_arg))
                    .map(|inv| (inv.items.len() % 12) as u8)
                    .unwrap_or(1);
                profiles::create_profile(
                    Path::new(card_arg),
                    &name,
                    next_avatar,
                    "",
                    "sakura",
                    "prism-rays",
                )
            } else {
                profiles::inspect_profiles_inventory(Path::new(card_arg))
            };
            match res {
                Ok(inv) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&inv).unwrap_or_default());
                    } else {
                        println!(
                            "Profiles on {} (manifest_exists={}, active={}, boot_picker={}, ignored_apple_double={}):",
                            inv.card_path,
                            inv.manifest_exists,
                            inv.manifest.active_uid,
                            inv.manifest.show_boot_picker,
                            inv.ignored_apple_double_count
                        );
                        for item in &inv.items {
                            let p = &item.profile;
                            let role = if p.is_owner { "OWNER" } else { "SECONDARY" };
                            let pin = if p.pin_combo.is_empty() {
                                "none"
                            } else {
                                p.pin_combo.as_str()
                            };
                            println!(
                                "  - {} [{}] ({}) active={} theme={} fx={} pin={} playtime={} nds_saves={} ctr_saves={} ctr_3ds_titles={}",
                                p.display_name,
                                p.uid8,
                                role,
                                p.uid8 == inv.manifest.active_uid,
                                p.theme_id,
                                p.backdrop_fx_id,
                                pin,
                                item.playtime_entries,
                                item.nds_save_count,
                                item.ctr_save_count,
                                item.ctr_3ds_save_count
                            );
                        }
                        if let Some(ref journal) = inv.pending_swap_journal {
                            println!(
                                "  Pending 3DS Swap Recovery: state={} title={} from={} to={} files={}",
                                journal.state,
                                journal.title_id_hex,
                                journal.from_uid,
                                journal.to_uid,
                                journal.file_count
                            );
                        }
                        if !inv.active_3ds_owners.is_empty() {
                            println!("  3DS Live Save Ownership ({}):", inv.active_3ds_owners.len());
                            for owner in &inv.active_3ds_owners {
                                println!(
                                    "    * {} -> {} (sha256={})",
                                    owner.title_id_hex, owner.owner_uid, owner.sha256_hex
                                );
                            }
                        }
                        if !inv.quarantined_saves.is_empty() {
                            println!("  Quarantined HOME Menu Saves ({}):", inv.quarantined_saves.len());
                            for q in &inv.quarantined_saves {
                                println!(
                                    "    * {} (title={}, ts={}, files={}, bytes={})",
                                    q.dir_name, q.title_id_hex, q.timestamp, q.file_count, q.total_bytes
                                );
                            }
                        }
                        for w in &inv.warnings {
                            println!("  warning: {w}");
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    process::exit(1);
                }
            }
        }
        other => {
            eprintln!("Unknown subcommand '{other}'");
            print_help();
            process::exit(2);
        }
    }
}
