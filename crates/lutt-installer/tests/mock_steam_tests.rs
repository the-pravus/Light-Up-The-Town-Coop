//! End-to-end integration tests executing the compiled `LUTT-Coop-Setup.exe`
//! binary in headless CLI mode against isolated mock-Steam directories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const BIN_PATH: &str = env!("CARGO_BIN_EXE_LUTT-Coop-Setup");
const GAME_EXE_REL: &str = r"LightUpTheTown\Binaries\Win64\LightUpTheTown-Win64-Shipping.exe";
const PROXY_DLL_REL: &str = r"LightUpTheTown\Binaries\Win64\winhttp.dll";

static INT_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = INT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "lutt_inst_int_{}_{}_{}",
            tag,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compiled_exe_has_asinvoker_commoncontrols_manifest_and_version_cli() {
    let exe_bytes = fs::read(BIN_PATH).expect("read LUTT-Coop-Setup.exe");
    assert!(exe_bytes.starts_with(b"MZ"), "installer must be valid PE");

    // Verify embedded Win32 manifest contains asInvoker + CommonControls v6.
    let needle_uac = br#"level="asInvoker""#;
    let needle_cc6 = b"Microsoft.Windows.Common-Controls";
    assert!(
        exe_bytes.windows(needle_uac.len()).any(|w| w == needle_uac),
        "embedded Win32 manifest missing asInvoker"
    );
    assert!(
        exe_bytes.windows(needle_cc6.len()).any(|w| w == needle_cc6),
        "embedded Win32 manifest missing CommonControls v6"
    );

    let out = Command::new(BIN_PATH).arg("--version").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("LUTT-Coop-Setup 1.2.0"), "stdout: {stdout}");
    assert!(stdout.contains("sha256="), "stdout: {stdout}");

    let help = Command::new(BIN_PATH).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(help_out.contains("--install"));
    assert!(help_out.contains("--uninstall"));
    assert!(help_out.contains("--status"));

    let bad = Command::new(BIN_PATH).arg("--not-a-valid-flag").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn cli_mock_steam_install_backup_legacy_move_and_uninstall_e2e() {
    let tmp = TempDir::new("cli_e2e");
    let game_dir = tmp.path().join("Light Up The Town");
    let exe_path = game_dir.join(GAME_EXE_REL);
    fs::create_dir_all(exe_path.parent().unwrap()).unwrap();
    fs::write(&exe_path, b"MOCK_UNTESTED_GAME_EXE_CONTENT").unwrap();

    // Seed mock legacy UE4SS loader & proxy DLL remnants
    let dwmapi = game_dir.join(r"LightUpTheTown\Binaries\Win64\dwmapi.dll");
    let ue4ss_dir = game_dir.join(r"LightUpTheTown\Binaries\Win64\ue4ss");
    let xinput_proxy = game_dir.join(r"LightUpTheTown\Binaries\Win64\xinput1_3.dll");
    fs::create_dir_all(ue4ss_dir.join("Mods")).unwrap();
    fs::write(&dwmapi, b"DWMAPI_OLD").unwrap();
    fs::write(ue4ss_dir.join(r"Mods\init.lua"), b"print('old')").unwrap();
    fs::write(&xinput_proxy, b"XINPUT_OLD").unwrap();

    // Seed isolated solo saves
    let save_dir = tmp.path().join("SoloSaves");
    let backup_dir = tmp.path().join("Backups");
    fs::create_dir_all(&save_dir).unwrap();
    let master_sav = b"GVAS_MOCK_SOLO_MASTER_SAVE_BYTES";
    let user_sav = b"GVAS_MOCK_USER_0_BYTES";
    fs::write(save_dir.join("MasterSaveData.sav"), master_sav).unwrap();
    fs::write(save_dir.join("user_0.sav"), user_sav).unwrap();

    // 1. --status --json before install
    let st1 = Command::new(BIN_PATH)
        .args(["--status", "--path"])
        .arg(&game_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(st1.status.success());
    let json1 = String::from_utf8_lossy(&st1.stdout);
    assert!(json1.contains("\"mod_status\":\"not_installed\""), "{json1}");
    assert!(json1.contains("\"game_exe_verified\":false"), "{json1}");
    assert!(json1.contains("dwmapi.dll"), "{json1}");
    assert!(json1.contains("xinput1_3.dll"), "{json1}");
    assert!(json1.contains("ue4ss"), "{json1}");

    let is_real_dll = json1.contains("\"is_real\":true");

    // 2. --install WITHOUT --force must refuse untested EXE (exit code 4 if real DLL, else 1)
    let no_force = Command::new(BIN_PATH)
        .args(["--install", "--path"])
        .arg(&game_dir)
        .arg("--save-dir")
        .arg(&save_dir)
        .arg("--backup-dir")
        .arg(&backup_dir)
        .output()
        .unwrap();
    assert_eq!(no_force.status.code(), Some(if is_real_dll { 4 } else { 1 }));
    assert!(!game_dir.join(PROXY_DLL_REL).exists());

    if !is_real_dll {
        // Placeholder build refuses install by contract; remaining steps require real DLL.
        return;
    }

    // 3. --install WITH --force --disable-legacy succeeds atomically
    let inst = Command::new(BIN_PATH)
        .args(["--install", "--path"])
        .arg(&game_dir)
        .args(["--disable-legacy", "--force", "--save-dir"])
        .arg(&save_dir)
        .arg("--backup-dir")
        .arg(&backup_dir)
        .output()
        .unwrap();
    assert!(
        inst.status.success(),
        "install failed: stdout={} stderr={}",
        String::from_utf8_lossy(&inst.stdout),
        String::from_utf8_lossy(&inst.stderr)
    );

    let installed_dll = game_dir.join(PROXY_DLL_REL);
    assert!(installed_dll.is_file());
    let dll_bytes = fs::read(&installed_dll).unwrap();
    assert!(dll_bytes.len() >= 65_536 && dll_bytes.starts_with(b"MZ"));

    // No stray .tmp.* files left in Win64 dir
    for entry in fs::read_dir(installed_dll.parent().unwrap()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains(".tmp."), "stray temp file left: {name}");
    }

    // Verify solo saves untouched & backup zip created
    assert_eq!(fs::read(save_dir.join("MasterSaveData.sav")).unwrap(), master_sav);
    assert_eq!(fs::read(save_dir.join("user_0.sav")).unwrap(), user_sav);
    let zips: Vec<PathBuf> = fs::read_dir(&backup_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("zip"))
        .collect();
    assert_eq!(zips.len(), 1, "expected 1 solo backup zip");
    let zip_data = fs::read(&zips[0]).unwrap();
    assert!(zip_data.starts_with(b"PK\x03\x04"));
    assert!(zip_data.windows(master_sav.len()).any(|w| w == master_sav));

    // Verify legacy remnants safely moved to _disabled_mods/<ts>/
    assert!(!dwmapi.exists());
    assert!(!ue4ss_dir.exists());
    assert!(!xinput_proxy.exists());
    let disabled_root = game_dir.join("_disabled_mods");
    let ts_dirs: Vec<PathBuf> = fs::read_dir(&disabled_root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(ts_dirs.len(), 1);
    assert_eq!(
        fs::read(ts_dirs[0].join(r"LightUpTheTown\Binaries\Win64\xinput1_3.dll")).unwrap(),
        b"XINPUT_OLD"
    );
    assert_eq!(
        fs::read(ts_dirs[0].join(r"LightUpTheTown\Binaries\Win64\ue4ss\Mods\init.lua")).unwrap(),
        b"print('old')"
    );

    // 4. --status --json reports installed and 0 legacy mods
    let st2 = Command::new(BIN_PATH)
        .args(["--status", "--path"])
        .arg(&game_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(st2.status.success());
    let json2 = String::from_utf8_lossy(&st2.stdout);
    assert!(json2.contains("\"mod_status\":\"installed\""), "{json2}");
    assert!(json2.contains("\"legacy_mods_detected\":[]"), "{json2}");

    // 5. --uninstall --silent removes winhttp.dll with empty stdout & leaves saves/backups intact
    let un = Command::new(BIN_PATH)
        .args(["--uninstall", "--path"])
        .arg(&game_dir)
        .arg("--silent")
        .output()
        .unwrap();
    assert!(un.status.success());
    assert!(un.stdout.is_empty(), "expected silent stdout, got: {:?}", String::from_utf8_lossy(&un.stdout));
    assert!(!installed_dll.exists());
    assert!(zips[0].is_file());
    assert_eq!(fs::read(save_dir.join("MasterSaveData.sav")).unwrap(), master_sav);

    // 6. Invalid explicit path returns exit code 1
    let bad_path = Command::new(BIN_PATH)
        .args(["--status", "--path"])
        .arg(tmp.path().join("DoesNotExist"))
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(bad_path.status.code(), Some(1));
}

#[test]
fn cli_readonly_auto_discover_status_smoke() {
    let out = Command::new(BIN_PATH)
        .args(["--status", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let json = String::from_utf8_lossy(&out.stdout);
    assert!(json.starts_with('{') && json.trim_end().ends_with('}'), "{json}");
    assert!(json.contains("\"installer_version\":\"1.2.0\""), "{json}");
    // If real Steam install exists on this host, verify exact stock EXE SHA-256 match.
    let real_exe = Path::new(
        r"C:\Program Files (x86)\Steam\steamapps\common\Light Up The Town\LightUpTheTown\Binaries\Win64\LightUpTheTown-Win64-Shipping.exe",
    );
    if real_exe.is_file() {
        assert!(json.contains("\"game_exe_verified\":true"), "{json}");
        assert!(
            json.contains("961dc5b66f0c727fc080dc4c24acbe4e25ea232e184aa45d4fd08f9e70a1029c"),
            "{json}"
        );
    }
}

fn make_marked_pe(marker: &[u8], fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; 70_000];
    bytes[0] = b'M';
    bytes[1] = b'Z';
    bytes[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    bytes[0x200..0x200 + marker.len()].copy_from_slice(marker);
    bytes
}

#[test]
fn cli_cross_edition_upgrade_backup_and_restore_e2e() {
    let tmp = TempDir::new("cli_cross_ed");
    let game_dir = tmp.path().join("Light Up The Town");
    let exe_path = game_dir.join(GAME_EXE_REL);
    fs::create_dir_all(exe_path.parent().unwrap()).unwrap();
    fs::write(&exe_path, b"MOCK_GAME_EXE").unwrap();

    let save_dir = tmp.path().join("Saves");
    let backup_dir = tmp.path().join("Backups");
    fs::create_dir_all(&save_dir).unwrap();
    fs::write(save_dir.join("MasterSaveData.sav"), b"SOLO_SAVE").unwrap();

    let solo_dll = make_marked_pe(b"\0LUTT_MOD_EDITION=community_patch:1.0.0\0", 0x31);
    let coop_dll = make_marked_pe(b"\0LUTT_MOD_EDITION=coop:1.2.0\0", 0x32);
    let target_dll = game_dir.join(PROXY_DLL_REL);
    let prev_bak = target_dll.parent().unwrap().join("winhttp.dll.prev_edition.bak");
    let ext_dll = tmp.path().join("coop_winhttp.dll");
    fs::write(&target_dll, &solo_dll).unwrap();
    fs::write(&ext_dll, &coop_dll).unwrap();

    // Status reports other_edition with community_patch:1.0.0.
    let st = Command::new(BIN_PATH)
        .args(["--status", "--game-dir"])
        .arg(&game_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(st.status.success());
    let st_json = String::from_utf8_lossy(&st.stdout);
    assert!(st_json.contains("\"installed_dll_kind\":\"other_edition\""), "{st_json}");
    assert!(st_json.contains("\"installed_dll_edition\":\"community_patch:1.0.0\""), "{st_json}");

    // Quiet install without --force refuses before overwriting (exit 4 on mock EXE, or 5 for edition guard).
    let blocked = Command::new(BIN_PATH)
        .args(["--install", "--quiet", "--game-dir"])
        .arg(&game_dir)
        .arg("--dll")
        .arg(&ext_dll)
        .args(["--save-dir"])
        .arg(&save_dir)
        .args(["--backup-dir"])
        .arg(&backup_dir)
        .output()
        .unwrap();
    assert!(
        blocked.status.code() == Some(4) || blocked.status.code() == Some(5),
        "unexpected exit code: {:?}",
        blocked.status.code()
    );
    assert_eq!(fs::read(&target_dll).unwrap(), solo_dll);

    // Install with --force backs up previous edition and replaces winhttp.dll.
    let ok = Command::new(BIN_PATH)
        .args(["--install", "--quiet", "--force", "--game-dir"])
        .arg(&game_dir)
        .arg("--dll")
        .arg(&ext_dll)
        .args(["--save-dir"])
        .arg(&save_dir)
        .args(["--backup-dir"])
        .arg(&backup_dir)
        .output()
        .unwrap();
    assert!(ok.status.success(), "stderr={}", String::from_utf8_lossy(&ok.stderr));
    assert_eq!(fs::read(&prev_bak).unwrap(), solo_dll);
    assert_eq!(fs::read(&target_dll).unwrap(), coop_dll);

    // Verify status now sees coop:1.2.0.
    let st_after = Command::new(BIN_PATH)
        .args(["--status", "--game-dir"])
        .arg(&game_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(st_after.status.success());
    let after_json = String::from_utf8_lossy(&st_after.stdout);
    assert!(after_json.contains("\"installed_dll_kind\":\"coop\""), "{after_json}");
    assert!(after_json.contains("\"installed_dll_edition\":\"coop:1.2.0\""), "{after_json}");

    // Uninstall restores community_patch:1.0.0 cleanly.
    let un = Command::new(BIN_PATH)
        .args(["--uninstall", "--quiet", "--game-dir"])
        .arg(&game_dir)
        .output()
        .unwrap();
    assert!(un.status.success());
    assert_eq!(fs::read(&target_dll).unwrap(), solo_dll);
    assert!(!prev_bak.exists());
}
