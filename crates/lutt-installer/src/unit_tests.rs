//! Unit tests covering mock-Steam VDF/ACF discovery, pre-flight guards,
//! legacy mod archival, solo-save zip backup, atomic install/uninstall, and CLI parsing.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::cli::{format_status_human, format_status_json, parse_args, Command};
use crate::installer::{
    inspect_status_with_payload, install_mod_with_payload, uninstall_mod, InstallRequest,
    InstallerError, ModInstallState, ProcessProbe, MOD_VERSION, PREV_EDITION_BACKUP_NAME,
    THIRDPARTY_BACKUP_NAME,
};
use crate::safety::{self, detect_dll_edition_bytes, ExistingDllKind};
use crate::sha256::{sha256_bytes, to_hex_lower};
use crate::steam::{
    discover_game_in_steam_roots, resolve_game_root, DiscoverySource, GAME_EXE_REL, PROXY_DLL_REL,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "lutt_inst_unit_{}_{}_{}",
            tag,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct MockProbe {
    game_running: bool,
    steam_running: bool,
}

impl ProcessProbe for MockProbe {
    fn is_game_running(&self) -> bool {
        self.game_running
    }
    fn is_steam_running(&self) -> bool {
        self.steam_running
    }
}

fn make_fake_pe_dll_with_marker(seed: u8, marker: Option<&[u8]>) -> (Vec<u8>, String) {
    let mut data = vec![seed; 70_000];
    data[0] = b'M';
    data[1] = b'Z';
    data[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    data[0x80..0x84].copy_from_slice(b"PE\0\0");
    if let Some(m) = marker {
        data[0x200..0x200 + m.len()].copy_from_slice(m);
    }
    let sha = to_hex_lower(&sha256_bytes(&data));
    (data, sha)
}

fn make_fake_pe_dll(seed: u8) -> (Vec<u8>, String) {
    make_fake_pe_dll_with_marker(seed, Some(b"\0LUTT_MOD_EDITION=coop:1.2.0\0"))
}

fn create_mock_game(root: &Path) -> PathBuf {
    let exe = root.join(GAME_EXE_REL);
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, b"MZ_MOCK_SHIPPING_EXE_BYTES").unwrap();
    exe
}

#[test]
fn mock_steam_multi_library_vdf_and_acf_discovery() {
    let tmp = TempDir::new("steam_disc");
    let steam_main = tmp.path().join("SteamMain");
    let steam_lib2 = tmp.path().join("SteamLib2");
    fs::create_dir_all(steam_main.join("steamapps")).unwrap();
    fs::create_dir_all(steam_lib2.join("steamapps")).unwrap();

    let lib2_escaped = steam_lib2.to_string_lossy().replace('\\', "\\\\");
    let vdf = format!(
        "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
        steam_main.to_string_lossy().replace('\\', "\\\\"),
        lib2_escaped
    );
    fs::write(steam_main.join("steamapps").join("libraryfolders.vdf"), vdf).unwrap();

    let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"3419910\"\n\t\"installdir\"\t\t\"Custom LUTT Folder\"\n\t\"buildid\"\t\t\"27239059\"\n}\n";
    fs::write(steam_lib2.join("steamapps").join("appmanifest_3419910.acf"), acf).unwrap();

    let game_dir = steam_lib2.join("steamapps").join("common").join("Custom LUTT Folder");
    let exe_path = create_mock_game(&game_dir);

    let found = discover_game_in_steam_roots(&[steam_main]).expect("should discover in lib2");
    assert_eq!(found.game_dir, game_dir);
    assert_eq!(found.exe_path, exe_path);
    assert_eq!(found.build_id.as_deref(), Some("27239059"));
    assert_eq!(found.source, DiscoverySource::SteamManifest);

    // Manual path normalization from nested Win64 dir and EXE file itself.
    assert_eq!(resolve_game_root(&exe_path).unwrap().game_dir, game_dir);
    assert_eq!(resolve_game_root(exe_path.parent().unwrap()).unwrap().game_dir, game_dir);
    assert_eq!(resolve_game_root(&game_dir.join("LightUpTheTown")).unwrap().game_dir, game_dir);
}

#[test]
fn guards_block_running_game_placeholder_and_untested_exe() {
    let tmp = TempDir::new("guards");
    let game_dir = tmp.path().join("Game");
    create_mock_game(&game_dir);
    let (dll_bytes, dll_sha) = make_fake_pe_dll(0x41);

    let req = InstallRequest {
        game_dir: game_dir.clone(),
        save_dir: tmp.path().join("Saves"),
        backup_dir: tmp.path().join("Backups"),
        disable_legacy: false,
        force_unknown_exe: true,
        force_replace_edition: false,
    };

    // Placeholder DLL refused
    let err = install_mod_with_payload(
        &req,
        &MockProbe { game_running: false, steam_running: true },
        b"PLACEHOLDER",
        "deadbeef",
        false,
    )
    .unwrap_err();
    assert!(matches!(err, InstallerError::PlaceholderDll));
    assert!(!game_dir.join(PROXY_DLL_REL).exists());

    // Running game blocks install & uninstall (exit code 3)
    let running_probe = MockProbe { game_running: true, steam_running: true };
    let err = install_mod_with_payload(&req, &running_probe, &dll_bytes, &dll_sha, true).unwrap_err();
    assert!(matches!(err, InstallerError::GameRunning));
    assert_eq!(err.exit_code(), 3);
    let uerr = uninstall_mod(&game_dir, &running_probe).unwrap_err();
    assert!(matches!(uerr, InstallerError::GameRunning));

    // Untested EXE hash blocked unless --force (exit code 4)
    let mut no_force = req.clone();
    no_force.force_unknown_exe = false;
    let idle_probe = MockProbe { game_running: false, steam_running: false };
    let err = install_mod_with_payload(&no_force, &idle_probe, &dll_bytes, &dll_sha, true).unwrap_err();
    assert!(matches!(err, InstallerError::UntestedGameExe { .. }));
    assert_eq!(err.exit_code(), 4);
}

#[test]
fn full_install_backup_legacy_move_update_and_uninstall_lifecycle() {
    let tmp = TempDir::new("lifecycle");
    let game_dir = tmp.path().join("Light Up The Town");
    create_mock_game(&game_dir);

    // Seed legacy UE4SS mod / loader remnants
    let dwmapi = game_dir.join(r"LightUpTheTown\Binaries\Win64\dwmapi.dll");
    let ue4ss_dir = game_dir.join(r"LightUpTheTown\Binaries\Win64\ue4ss");
    let xinput_proxy = game_dir.join(r"LightUpTheTown\Binaries\Win64\xinput1_3.dll");
    fs::create_dir_all(ue4ss_dir.join("Mods")).unwrap();
    fs::write(&dwmapi, b"LEGACY_DWMAPI").unwrap();
    fs::write(ue4ss_dir.join(r"Mods\mods.txt"), b"-- legacy ue4ss").unwrap();
    fs::write(&xinput_proxy, b"LEGACY_XINPUT").unwrap();

    // Seed solo saves + non-save file
    let save_dir = tmp.path().join("SaveGames");
    let backup_dir = tmp.path().join("Backups");
    fs::create_dir_all(&save_dir).unwrap();
    let sav1 = b"GVAS_SOLO_MASTER_DATA_12345";
    let sav2 = b"GVAS_USER_0_SETTINGS_67890";
    fs::write(save_dir.join("MasterSaveData.sav"), sav1).unwrap();
    fs::write(save_dir.join("user_0.sav"), sav2).unwrap();
    fs::write(save_dir.join("ignore.txt"), b"not a save").unwrap();

    let probe = MockProbe { game_running: false, steam_running: true };
    let (dll_v1, sha_v1) = make_fake_pe_dll(0x11);
    let (dll_v2, sha_v2) = make_fake_pe_dll(0x22);

    // Pre-install status
    let st0 = inspect_status_with_payload(
        Some(&game_dir),
        save_dir.clone(),
        backup_dir.clone(),
        &probe,
        true,
        &sha_v1,
        dll_v1.len(),
    )
    .unwrap();
    assert_eq!(st0.mod_state, ModInstallState::NotInstalled);
    assert_eq!(st0.legacy_mods.len(), 3);
    let json0 = format_status_json(&st0);
    assert!(json0.contains("\"mod_status\":\"not_installed\""));
    assert!(json0.contains("dwmapi.dll"));

    // Install v1 with --disable-legacy
    let req = InstallRequest {
        game_dir: game_dir.clone(),
        save_dir: save_dir.clone(),
        backup_dir: backup_dir.clone(),
        disable_legacy: true,
        force_unknown_exe: true,
        force_replace_edition: false,
    };
    let res = install_mod_with_payload(&req, &probe, &dll_v1, &sha_v1, true).unwrap();
    assert_eq!(res.dll_sha256, sha_v1);
    assert!(res.dll_path.is_file());
    assert_eq!(safety::sha256_file(&res.dll_path).unwrap(), sha_v1);

    // Verify solo saves untouched & zip created with 2 .sav files
    assert_eq!(fs::read(save_dir.join("MasterSaveData.sav")).unwrap(), sav1);
    assert_eq!(fs::read(save_dir.join("user_0.sav")).unwrap(), sav2);
    let backup = res.save_backup.expect("backup zip should be created");
    assert_eq!(backup.file_count, 2);
    assert!(backup.zip_path.is_file());
    let zip_bytes = fs::read(&backup.zip_path).unwrap();
    assert!(zip_bytes.starts_with(b"PK\x03\x04"));
    assert!(zip_bytes.windows(sav1.len()).any(|w| w == sav1));
    assert!(!zip_bytes.windows(10).any(|w| w == b"ignore.txt"));

    // Verify legacy remnants moved (not deleted!) into _disabled_mods/<ts>/
    assert!(!dwmapi.exists());
    assert!(!ue4ss_dir.exists());
    assert!(!xinput_proxy.exists());
    let legacy = res.legacy_moved.expect("legacy move report");
    assert_eq!(legacy.moved_rel_paths.len(), 3);
    assert_eq!(
        fs::read(legacy.archive_dir.join(r"LightUpTheTown\Binaries\Win64\dwmapi.dll")).unwrap(),
        b"LEGACY_DWMAPI"
    );
    assert_eq!(
        fs::read(legacy.archive_dir.join(r"LightUpTheTown\Binaries\Win64\ue4ss\Mods\mods.txt")).unwrap(),
        b"-- legacy ue4ss"
    );
    assert_eq!(
        fs::read(legacy.archive_dir.join(r"LightUpTheTown\Binaries\Win64\xinput1_3.dll")).unwrap(),
        b"LEGACY_XINPUT"
    );

    // Status now shows InstalledCurrent for v1, UpdateAvailable for v2
    let st_v1 = inspect_status_with_payload(
        Some(&game_dir), save_dir.clone(), backup_dir.clone(), &probe, true, &sha_v1, dll_v1.len(),
    ).unwrap();
    assert!(matches!(st_v1.mod_state, ModInstallState::InstalledCurrent { .. }));
    assert!(st_v1.legacy_mods.is_empty());

    let st_v2 = inspect_status_with_payload(
        Some(&game_dir), save_dir.clone(), backup_dir.clone(), &probe, true, &sha_v2, dll_v2.len(),
    ).unwrap();
    assert!(matches!(st_v2.mod_state, ModInstallState::UpdateAvailable { .. }));

    // Atomic update to v2
    let res2 = install_mod_with_payload(&req, &probe, &dll_v2, &sha_v2, true).unwrap();
    assert_eq!(res2.dll_sha256, sha_v2);

    // Uninstall removes only winhttp.dll, preserves saves/backups/_disabled_mods
    let un1 = uninstall_mod(&game_dir, &probe).unwrap();
    assert!(un1.removed);
    assert!(!res.dll_path.exists());
    assert!(backup.zip_path.is_file());
    assert!(legacy.archive_dir.is_dir());
    assert_eq!(fs::read(save_dir.join("MasterSaveData.sav")).unwrap(), sav1);

    // Second uninstall is idempotent
    let un2 = uninstall_mod(&game_dir, &probe).unwrap();
    assert!(!un2.removed);
}

#[test]
fn cli_argument_parsing_covers_flags_and_errors() {
    let to_os = |slice: &[&str]| slice.iter().map(OsString::from).collect::<Vec<_>>();

    assert_eq!(
        parse_args(to_os(&["--status", "--json", "--path", r"C:\Game"])).unwrap(),
        Command::Status {
            path: Some(PathBuf::from(r"C:\Game")),
            json: true,
            verify_only: false,
        }
    );
    assert_eq!(
        parse_args(to_os(&["--verify", "--game-dir=C:\\Game", "--json"])).unwrap(),
        Command::Status {
            path: Some(PathBuf::from(r"C:\Game")),
            json: true,
            verify_only: true,
        }
    );
    assert_eq!(
        parse_args(to_os(&[
            "--install",
            "--path=C:\\Game",
            "--dll",
            r"C:\winhttp.dll",
            "--silent",
            "--disable-legacy",
            "--force",
            "--save-dir",
            "S",
            "--backup-dir=B",
        ]))
        .unwrap(),
        Command::Install {
            path: Some(PathBuf::from(r"C:\Game")),
            dll_path: Some(PathBuf::from(r"C:\winhttp.dll")),
            silent: true,
            disable_legacy: true,
            save_dir: Some(PathBuf::from("S")),
            backup_dir: Some(PathBuf::from("B")),
            force: true,
        }
    );
    assert_eq!(
        parse_args(to_os(&["--install", "--game-dir", r"C:\Game", "--quiet", "--force"])).unwrap(),
        Command::Install {
            path: Some(PathBuf::from(r"C:\Game")),
            dll_path: None,
            silent: true,
            disable_legacy: false,
            save_dir: None,
            backup_dir: None,
            force: true,
        }
    );
    assert_eq!(
        parse_args(to_os(&["--uninstall", "--silent"])).unwrap(),
        Command::Uninstall { path: None, silent: true }
    );
    assert_eq!(parse_args(to_os(&["--version"])).unwrap(), Command::Version);
    assert_eq!(parse_args(to_os(&["--help"])).unwrap(), Command::Help);

    assert!(parse_args(to_os(&["--install", "--uninstall"])).is_err());
    assert!(parse_args(to_os(&["--unknown-flag"])).is_err());
    assert!(parse_args(to_os(&["--status", "--path"])).is_err());
}

#[test]
fn detects_all_existing_dll_marker_states() {
    let (coop, _) = make_fake_pe_dll_with_marker(0x11, Some(b"\0LUTT_MOD_EDITION=coop:1.2.0\0"));
    assert_eq!(
        detect_dll_edition_bytes(&coop),
        ExistingDllKind::Coop {
            version: "1.2.0".to_string()
        }
    );

    let (solo, _) =
        make_fake_pe_dll_with_marker(0x22, Some(b"\0LUTT_MOD_EDITION=community_patch:1.0.0\0"));
    assert_eq!(
        detect_dll_edition_bytes(&solo),
        ExistingDllKind::OtherEdition {
            edition: "community_patch".to_string(),
            version: "1.0.0".to_string()
        }
    );

    let (third_party, _) = make_fake_pe_dll_with_marker(0x33, None);
    assert_eq!(detect_dll_edition_bytes(&third_party), ExistingDllKind::ThirdParty);
}

#[test]
fn upgrade_coop_replaces_in_place_without_backup_file() {
    let tmp = TempDir::new("upgrade_coop");
    let game_dir = tmp.path().join("Game");
    create_mock_game(&game_dir);
    let dll_path = game_dir.join(PROXY_DLL_REL);
    let (old_dll, _) = make_fake_pe_dll_with_marker(0x10, Some(b"\0LUTT_MOD_EDITION=coop:1.1.0\0"));
    let (new_dll, new_sha) =
        make_fake_pe_dll_with_marker(0x20, Some(b"\0LUTT_MOD_EDITION=coop:1.2.0\0"));
    fs::write(&dll_path, &old_dll).unwrap();

    let req = InstallRequest {
        game_dir: game_dir.clone(),
        save_dir: tmp.path().join("Saves"),
        backup_dir: tmp.path().join("Backups"),
        disable_legacy: false,
        force_unknown_exe: true,
        force_replace_edition: false,
    };
    let probe = MockProbe { game_running: false, steam_running: true };
    let res = install_mod_with_payload(&req, &probe, &new_dll, &new_sha, true).unwrap();
    assert_eq!(
        res.replaced_kind,
        ExistingDllKind::Coop {
            version: "1.1.0".to_string()
        }
    );
    assert_eq!(res.dll_backup_path, None);
    assert_eq!(fs::read(&dll_path).unwrap(), new_dll);

    let un = uninstall_mod(&game_dir, &probe).unwrap();
    assert!(un.removed);
    assert_eq!(un.restored_from, None);
    assert!(!dll_path.exists());
}

#[test]
fn community_patch_requires_confirmation_backs_up_and_restores_on_uninstall() {
    let tmp = TempDir::new("cross_ed");
    let game_dir = tmp.path().join("Game");
    create_mock_game(&game_dir);
    let dll_path = game_dir.join(PROXY_DLL_REL);
    let bak_path = dll_path.parent().unwrap().join(PREV_EDITION_BACKUP_NAME);
    let (solo_dll, _) =
        make_fake_pe_dll_with_marker(0x41, Some(b"\0LUTT_MOD_EDITION=community_patch:1.0.0\0"));
    let (coop_dll, coop_sha) =
        make_fake_pe_dll_with_marker(0x42, Some(b"\0LUTT_MOD_EDITION=coop:1.2.0\0"));
    fs::write(&dll_path, &solo_dll).unwrap();

    let probe = MockProbe { game_running: false, steam_running: false };
    let mut req = InstallRequest {
        game_dir: game_dir.clone(),
        save_dir: tmp.path().join("Saves"),
        backup_dir: tmp.path().join("Backups"),
        disable_legacy: false,
        force_unknown_exe: true,
        force_replace_edition: false,
    };

    let err = install_mod_with_payload(&req, &probe, &coop_dll, &coop_sha, true).unwrap_err();
    assert!(matches!(err, InstallerError::OtherEditionPresent { .. }));
    assert_eq!(err.exit_code(), 5);
    assert_eq!(fs::read(&dll_path).unwrap(), solo_dll);

    req.force_replace_edition = true;
    let res = install_mod_with_payload(&req, &probe, &coop_dll, &coop_sha, true).unwrap();
    assert_eq!(res.dll_backup_path.as_deref(), Some(bak_path.as_path()));
    assert_eq!(fs::read(&bak_path).unwrap(), solo_dll);
    assert_eq!(fs::read(&dll_path).unwrap(), coop_dll);

    let un = uninstall_mod(&game_dir, &probe).unwrap();
    assert!(un.removed);
    assert_eq!(un.restored_from.as_deref(), Some(bak_path.as_path()));
    assert_eq!(fs::read(&dll_path).unwrap(), solo_dll);
    assert!(!bak_path.exists());
}

#[test]
fn third_party_dll_backs_up_and_restores_on_uninstall() {
    let tmp = TempDir::new("thirdparty");
    let game_dir = tmp.path().join("Game");
    create_mock_game(&game_dir);
    let dll_path = game_dir.join(PROXY_DLL_REL);
    let bak_path = dll_path.parent().unwrap().join(THIRDPARTY_BACKUP_NAME);
    let (tp_dll, _) = make_fake_pe_dll_with_marker(0x55, None);
    let (coop_dll, coop_sha) =
        make_fake_pe_dll_with_marker(0x56, Some(b"\0LUTT_MOD_EDITION=coop:1.2.0\0"));
    fs::write(&dll_path, &tp_dll).unwrap();

    let probe = MockProbe { game_running: false, steam_running: false };
    let req = InstallRequest {
        game_dir: game_dir.clone(),
        save_dir: tmp.path().join("Saves"),
        backup_dir: tmp.path().join("Backups"),
        disable_legacy: false,
        force_unknown_exe: true,
        force_replace_edition: false,
    };
    let res = install_mod_with_payload(&req, &probe, &coop_dll, &coop_sha, true).unwrap();
    assert_eq!(res.dll_backup_path.as_deref(), Some(bak_path.as_path()));
    assert_eq!(fs::read(&bak_path).unwrap(), tp_dll);

    let un = uninstall_mod(&game_dir, &probe).unwrap();
    assert_eq!(un.restored_from.as_deref(), Some(bak_path.as_path()));
    assert_eq!(fs::read(&dll_path).unwrap(), tp_dll);
}

#[test]
fn human_status_uses_dynamic_v1_2_0_version_string() {
    let tmp = TempDir::new("human_ver");
    let game_dir = tmp.path().join("Game");
    create_mock_game(&game_dir);
    let save_dir = tmp.path().join("Saves");
    let backup_dir = tmp.path().join("Backups");
    let probe = MockProbe { game_running: false, steam_running: true };
    let (dll, sha) = make_fake_pe_dll(0x44);

    let st_pre = inspect_status_with_payload(
        Some(&game_dir),
        save_dir.clone(),
        backup_dir.clone(),
        &probe,
        true,
        &sha,
        dll.len(),
    )
    .unwrap();
    let txt_pre = format_status_human(&st_pre);
    assert!(txt_pre.contains(&format!("LUTT-Coop-Setup v{MOD_VERSION}")), "{txt_pre}");
    assert!(txt_pre.contains("v1.2.0"), "{txt_pre}");
    assert!(!txt_pre.contains("0.1.0"), "stale 0.1.0 leaked: {txt_pre}");

    let req = InstallRequest {
        game_dir: game_dir.clone(),
        save_dir: save_dir.clone(),
        backup_dir: backup_dir.clone(),
        disable_legacy: false,
        force_unknown_exe: true,
        force_replace_edition: false,
    };
    let _ = install_mod_with_payload(&req, &probe, &dll, &sha, true).unwrap();
    let st_post = inspect_status_with_payload(
        Some(&game_dir),
        save_dir,
        backup_dir,
        &probe,
        true,
        &sha,
        dll.len(),
    )
    .unwrap();
    let txt_post = format_status_human(&st_post);
    assert!(
        txt_post.contains(&format!("Installed (v{MOD_VERSION} Up to Date)")),
        "{txt_post}"
    );
    assert!(!txt_post.contains("0.1.0"), "stale 0.1.0 leaked: {txt_post}");
}
