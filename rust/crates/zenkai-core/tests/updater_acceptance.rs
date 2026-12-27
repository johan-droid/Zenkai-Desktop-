use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256, Sha512};
use std::process::Command;
use zenkai_core::storage::{Storage, WatchlistItem};
use zenkai_core::updater::{
    can_install_update_now, download_and_verify_update, extract_and_validate_archive,
    resolve_manifest_package_format, run_staged_archive_update_with_health_check,
    run_staged_update_with_health_check, stage_and_activate_update,
    verify_signed_manifest_with_key, verify_staged_binary_sha256, SignedReleaseManifest,
    UpdatePackageFormat, LEGACY_LINUX_EXE_NAME, LINUX_EXE_NAME, LINUX_PORTABLE_DIR_NAME,
};

/// End-to-end updater acceptance exercising:
/// 1. User SQLite v5 state + Watchlist before upgrade
/// 2. Interrupted / incomplete `.part` update recovery & digest rejection
/// 3. SSRF rejection & unverified-digest rejection
/// 4. Real executable script/ELF `--version` health check on upgrade -> pass
/// 5. Corrupted v1.1.3 upgrade failing subprocess health check -> automatic `.prev.bak` rollback
/// 6. Post-rollback restart + SQLite `PRAGMA quick_check` & user data integrity check
#[cfg(unix)]
#[test]
fn end_to_end_updater_interruption_health_rollback_and_sqlite_integrity() {
    use zenkai_core::security::{verify_sha256_hex, verify_sha512_base64};

    let tmp = std::env::temp_dir().join("zenkai_p71_updater_acceptance");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Initialize realistic user SQLite v5 DB before updating
    let db_path = tmp.join("user_data/zenkai-desktop/zenkai.db");
    {
        let (st, recovered) = Storage::open_file_with_recovery(&db_path).unwrap();
        assert!(!recovered);
        let mut s = st.load_settings().unwrap();
        s.theme = "light".into();
        s.accent_preset = "crimson".into();
        st.save_settings(&s).unwrap();
        st.upsert_watchlist(&WatchlistItem {
            media_id: 21,
            media_type: "ANIME".into(),
            title: "ONE PIECE".into(),
            list_status: "WATCHING".into(),
            progress: 1120,
            updated_at: 1_796_200_000,
        })
        .unwrap();
    }

    // Playback active must defer update installation
    assert!(can_install_update_now(true).is_err());
    assert!(can_install_update_now(false).is_ok());

    // 2. Simulate interrupted `.part` file & digest verification gate
    let active_bin = tmp.join("bin/zenkai-desktop");
    std::fs::create_dir_all(active_bin.parent().unwrap()).unwrap();
    let v111_script =
        b"#!/bin/sh\nif [ \"$1\" = \"--probe\" ]; then echo \"zenkai-v1.1.1 OK\"; exit 0; fi\n";
    std::fs::write(&active_bin, v111_script).unwrap();

    let staged_good = tmp.join("cache/zenkai-v1.1.2.staged");
    std::fs::create_dir_all(staged_good.parent().unwrap()).unwrap();
    let v112_script =
        b"#!/bin/sh\nif [ \"$1\" = \"--probe\" ]; then echo \"zenkai-v1.1.2 OK\"; exit 0; fi\n";
    // Write a simulated interrupted .part artifact and verify digest mismatch rejects it
    let interrupted_part = staged_good.with_extension("part");
    std::fs::write(&interrupted_part, &v112_script[..16]).unwrap();
    let expected_sha256 = format!("{:x}", Sha256::digest(v112_script));
    let expected_sha512 = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(Sha512::digest(v112_script))
    };
    assert!(
        verify_sha256_hex(&std::fs::read(&interrupted_part).unwrap(), &expected_sha256).is_err()
    );
    // Complete staged payload and verify both SHA-256 and SHA-512 match before activation
    std::fs::write(&interrupted_part, v112_script).unwrap();
    verify_sha256_hex(&std::fs::read(&interrupted_part).unwrap(), &expected_sha256).unwrap();
    verify_sha512_base64(&std::fs::read(&interrupted_part).unwrap(), &expected_sha512).unwrap();
    std::fs::rename(&interrupted_part, &staged_good).unwrap();

    // 3. Reject SSRF & missing digest in async downloader
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        assert!(download_and_verify_update(
            "https://127.0.0.1/bad.bin",
            &tmp.join("cache/ssrf.bin"),
            Some(&expected_sha256),
            None
        )
        .await
        .is_err());
        assert!(download_and_verify_update(
            "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.1.2/zenkai",
            &tmp.join("cache/nodigest.bin"),
            None,
            None
        )
        .await
        .is_err());
    });

    // 4. Real subprocess health-checked upgrade v1.1.1 -> v1.1.2
    let ok_upgrade = run_staged_update_with_health_check(&staged_good, &active_bin, "1.1.2", |p| {
        Command::new(p)
            .arg("--probe")
            .output()
            .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("v1.1.2"))
            .unwrap_or(false)
    })
    .unwrap();
    assert!(ok_upgrade);
    assert!(!active_bin.with_extension("prev.bak").exists());

    // 5. Stage broken v1.1.3 binary that exits non-zero on `--probe` -> triggers automatic rollback to v1.1.2
    let staged_broken = tmp.join("cache/zenkai-v1.1.3-broken.staged");
    let broken_script = b"#!/bin/sh\necho \"FATAL init crash\" >&2\nexit 134\n";
    std::fs::write(&staged_broken, broken_script).unwrap();
    let ok_broken =
        run_staged_update_with_health_check(&staged_broken, &active_bin, "1.1.3", |p| {
            Command::new(p)
                .arg("--probe")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
        .unwrap();
    assert!(!ok_broken, "broken binary must trigger automatic rollback");

    // 6. Verify rolled-back active binary executes cleanly as v1.1.2 and SQLite v5 DB is completely intact
    let out = Command::new(&active_bin).arg("--probe").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("zenkai-v1.1.2 OK"));

    // Simulate interrupted staging temp file left behind before manual activation
    let receipt = stage_and_activate_update(&staged_good, &active_bin, "1.1.2").unwrap();
    assert!(receipt.backup_path.exists());

    let (st_after, rec_after) = Storage::open_file_with_recovery(&db_path).unwrap();
    assert!(
        !rec_after,
        "SQLite DB must pass quick_check without recovery needed"
    );
    assert_eq!(st_after.schema_version().unwrap(), 7);
    assert_eq!(st_after.load_settings().unwrap().theme, "light");
    assert_eq!(st_after.load_settings().unwrap().accent_preset, "crimson");
    assert_eq!(st_after.list_watchlist().unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(&tmp);
}

fn build_tar_gz_entries(out_path: &std::path::Path, entries: &[(&str, Option<&[u8]>, u32)]) {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    let file = std::fs::File::create(out_path).unwrap();
    let gz = GzEncoder::new(file, Compression::fast());
    let mut builder = tar::Builder::new(gz);
    for (path, content_opt, mode) in entries {
        let mut hdr = tar::Header::new_gnu();
        hdr.set_mode(*mode);
        hdr.set_cksum();
        match content_opt {
            Some(bytes) => {
                hdr.set_entry_type(tar::EntryType::Regular);
                hdr.set_size(bytes.len() as u64);
                builder.append_data(&mut hdr, path, *bytes).unwrap();
            }
            None => {
                hdr.set_entry_type(tar::EntryType::Directory);
                hdr.set_size(0);
                builder
                    .append_data(&mut hdr, path, std::io::empty())
                    .unwrap();
            }
        }
    }
    builder.into_inner().unwrap().finish().unwrap();
}

/// Writes a tar.gz whose raw tar header contains an unsafe path (like `../escape`)
/// bypassing `tar::Builder::append_data`'s client-side `..` rejection.
fn build_raw_unsafe_tar_gz(
    out_path: &std::path::Path,
    raw_name: &str,
    entry_type: tar::EntryType,
    link_target: Option<&str>,
    content: &[u8],
) {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write as _;

    let mut hdr = tar::Header::new_gnu();
    hdr.set_entry_type(entry_type);
    hdr.set_mode(0o644);
    hdr.set_size(content.len() as u64);
    let name_bytes = raw_name.as_bytes();
    assert!(name_bytes.len() <= 99);
    let raw_hdr = hdr.as_mut_bytes();
    raw_hdr[0..100].fill(0);
    raw_hdr[0..name_bytes.len()].copy_from_slice(name_bytes);
    if let Some(lt) = link_target {
        let lbytes = lt.as_bytes();
        assert!(lbytes.len() <= 99);
        raw_hdr[157..257].fill(0);
        raw_hdr[157..157 + lbytes.len()].copy_from_slice(lbytes);
    }
    hdr.set_cksum();

    let file = std::fs::File::create(out_path).unwrap();
    let mut gz = GzEncoder::new(file, Compression::fast());
    gz.write_all(hdr.as_bytes()).unwrap();
    if !content.is_empty() {
        gz.write_all(content).unwrap();
        let rem = content.len() % 512;
        if rem != 0 {
            gz.write_all(&vec![0u8; 512 - rem]).unwrap();
        }
    }
    gz.write_all(&[0u8; 1024]).unwrap();
    gz.finish().unwrap();
}

fn build_zip_entries(out_path: &std::path::Path, entries: &[(&str, Option<&[u8]>, u32)]) {
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    let file = std::fs::File::create(out_path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    for (name, content_opt, unix_mode) in entries {
        let opts = SimpleFileOptions::default().unix_permissions(*unix_mode);
        match content_opt {
            Some(bytes) => {
                writer.start_file(*name, opts).unwrap();
                writer.write_all(bytes).unwrap();
            }
            None => {
                writer.add_directory(*name, opts).unwrap();
            }
        }
    }
    writer.finish().unwrap();
}

fn sha_file(path: &std::path::Path) -> String {
    format!("{:x}", Sha256::digest(std::fs::read(path).unwrap()))
}

#[test]
fn linux_tar_gz_archive_installs_updates_renderer_and_rolls_back_on_failed_health() {
    let tmp = std::env::temp_dir().join(format!("zenkai_tar_e2e_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app_dir = tmp.join("app");
    let renderer_dir = app_dir.join("renderer/assets");
    std::fs::create_dir_all(&renderer_dir).unwrap();

    let target_bin = app_dir.join(LINUX_EXE_NAME);
    std::fs::write(&target_bin, b"exe-v1").unwrap();
    std::fs::write(app_dir.join("renderer/index.html"), b"<html>v1</html>").unwrap();
    std::fs::write(app_dir.join("renderer/assets/v1.js"), b"console.log(1)").unwrap();

    // Build v2 .tar.gz matching authoritative Linux release structure; save locally under an
    // untrusted `.bin` filename to prove format selection uses verified manifest metadata, not extension.
    let root_dir = format!("{LINUX_PORTABLE_DIR_NAME}/");
    let exe_entry = format!("{LINUX_PORTABLE_DIR_NAME}/{LINUX_EXE_NAME}");
    let renderer_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/");
    let index_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/index.html");
    let assets_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/assets/");
    let v2_js_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/assets/v2.js");
    let v2_tar = tmp.join("downloaded_untrusted_name.bin");
    build_tar_gz_entries(
        &v2_tar,
        &[
            (root_dir.as_str(), None, 0o755),
            (exe_entry.as_str(), Some(b"exe-v2"), 0o755),
            (renderer_entry.as_str(), None, 0o755),
            (index_entry.as_str(), Some(b"<html>v2</html>"), 0o644),
            (assets_entry.as_str(), None, 0o755),
            (v2_js_entry.as_str(), Some(b"console.log(2)"), 0o644),
        ],
    );

    let signing_key = SigningKey::from_bytes(&[7u8; 32]);
    let vk_b64 = B64.encode(signing_key.verifying_key().as_bytes());
    let manifest_v2 = SignedReleaseManifest {
        version: "1.2.1".into(),
        target_os: "linux".into(),
        target_arch: "x86_64".into(),
        asset_name: "zenkai-desktop-rust-1.2.1-linux-x86_64.tar.gz".into(),
        asset_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.2.1/zenkai-desktop-rust-1.2.1-linux-x86_64.tar.gz".into(),
        package_format: Some("tar.gz".into()),
        sha256: sha_file(&v2_tar),
        issued_at_unix: 1_700_000_000,
        expires_at_unix: 1_700_600_000,
        manifest_seq: 1,
    };
    let m_bytes = serde_json::to_vec(&manifest_v2).unwrap();
    let sig = B64.encode(signing_key.sign(&m_bytes).to_bytes());
    let verified_v2 = verify_signed_manifest_with_key(
        &m_bytes,
        &sig,
        &vk_b64,
        "1.2.0",
        "linux",
        "x86_64",
        1_700_100_000,
        0,
    )
    .unwrap();
    assert_eq!(
        resolve_manifest_package_format(&verified_v2).unwrap(),
        UpdatePackageFormat::TarGz
    );

    let ok = run_staged_archive_update_with_health_check(&v2_tar, &verified_v2, &target_bin, |p| {
        p == target_bin
            && std::fs::read(p).unwrap() == b"exe-v2"
            && app_dir.join("renderer/assets/v2.js").is_file()
    })
    .unwrap();
    assert!(ok, "valid Linux tar.gz archive update must succeed");
    assert_eq!(std::fs::read(&target_bin).unwrap(), b"exe-v2");
    assert_eq!(
        std::fs::read(app_dir.join("renderer/index.html")).unwrap(),
        b"<html>v2</html>"
    );
    assert!(!app_dir.join("renderer/assets/v1.js").exists());

    // Tampered archive rejected pre-extraction without touching v2 installation
    let tampered = tmp.join("tampered.tar.gz");
    let mut bad_bytes = std::fs::read(&v2_tar).unwrap();
    bad_bytes[10] ^= 0xFF;
    std::fs::write(&tampered, &bad_bytes).unwrap();
    assert!(run_staged_archive_update_with_health_check(
        &tampered,
        &verified_v2,
        &target_bin,
        |_| true,
    )
    .is_err());
    assert_eq!(std::fs::read(&target_bin).unwrap(), b"exe-v2");

    // Failed health check rolls back BOTH executable and renderer completely
    let v3_js_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/assets/v3-bad.js");
    let v3_tar = tmp.join("v3-broken.tar.gz");
    build_tar_gz_entries(
        &v3_tar,
        &[
            (root_dir.as_str(), None, 0o755),
            (exe_entry.as_str(), Some(b"exe-v3-broken"), 0o755),
            (renderer_entry.as_str(), None, 0o755),
            (index_entry.as_str(), Some(b"<html>v3-bad</html>"), 0o644),
            (assets_entry.as_str(), None, 0o755),
            (v3_js_entry.as_str(), Some(b"bad"), 0o644),
        ],
    );
    let manifest_v3 = SignedReleaseManifest {
        version: "1.2.2".into(),
        asset_name: "zenkai-desktop-rust-1.2.2-linux-x86_64.tar.gz".into(),
        asset_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.2.2/zenkai-desktop-rust-1.2.2-linux-x86_64.tar.gz".into(),
        sha256: sha_file(&v3_tar),
        manifest_seq: 2,
        ..manifest_v2
    };
    let rolled_ok =
        run_staged_archive_update_with_health_check(&v3_tar, &manifest_v3, &target_bin, |_| false)
            .unwrap();
    assert!(!rolled_ok, "failed health check must roll back");
    assert_eq!(std::fs::read(&target_bin).unwrap(), b"exe-v2");
    assert_eq!(
        std::fs::read(app_dir.join("renderer/index.html")).unwrap(),
        b"<html>v2</html>"
    );
    assert!(app_dir.join("renderer/assets/v2.js").is_file());
    assert!(!app_dir.join("renderer/assets/v3-bad.js").exists());

    // Zero staging or backup residue in target dir
    let leftover: Vec<_> = std::fs::read_dir(&app_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        leftover.len(),
        2,
        "unexpected residue in app_dir: {leftover:?}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn windows_zip_archive_installs_companions_and_rolls_back_atomically() {
    let tmp = std::env::temp_dir().join(format!("zenkai_zip_e2e_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app_dir = tmp.join("win-app");
    std::fs::create_dir_all(app_dir.join("renderer")).unwrap();

    let target_bin = app_dir.join("zenkai-desktop.exe");
    let dll_path = app_dir.join("libmpv-2.dll");
    std::fs::write(&target_bin, b"MZ-v1").unwrap();
    std::fs::write(&dll_path, b"DLL-v1").unwrap();
    std::fs::write(app_dir.join("renderer/index.html"), b"<html>win-v1</html>").unwrap();

    let v2_zip = tmp.join("zenkai-desktop-rust-1.2.1-windows-x64.zip");
    build_zip_entries(
        &v2_zip,
        &[
            ("zenkai-desktop.exe", Some(b"MZ-v2"), 0o755),
            ("libmpv-2.dll", Some(b"DLL-v2"), 0o755),
            ("renderer/", None, 0o755),
            ("renderer/index.html", Some(b"<html>win-v2</html>"), 0o644),
            ("renderer/app-v2.js", Some(b"win2"), 0o644),
        ],
    );

    let manifest_v2 = SignedReleaseManifest {
        version: "1.2.1".into(),
        target_os: "windows".into(),
        target_arch: "x86_64".into(),
        asset_name: "zenkai-desktop-rust-1.2.1-windows-x64.zip".into(),
        asset_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.2.1/zenkai-desktop-rust-1.2.1-windows-x64.zip".into(),
        package_format: Some("zip".into()),
        sha256: sha_file(&v2_zip),
        issued_at_unix: 1_700_000_000,
        expires_at_unix: 1_700_600_000,
        manifest_seq: 1,
    };

    let ok = run_staged_archive_update_with_health_check(&v2_zip, &manifest_v2, &target_bin, |p| {
        std::fs::read(p).unwrap() == b"MZ-v2" && std::fs::read(&dll_path).unwrap() == b"DLL-v2"
    })
    .unwrap();
    assert!(ok, "valid Windows zip archive update must succeed");
    assert_eq!(std::fs::read(&target_bin).unwrap(), b"MZ-v2");
    assert_eq!(std::fs::read(&dll_path).unwrap(), b"DLL-v2");
    assert!(app_dir.join("renderer/app-v2.js").is_file());

    // Unhealthy v3 introduces an extra DLL + modified libmpv + modified renderer -> must roll back ALL
    let v3_zip = tmp.join("zenkai-desktop-rust-1.2.2-windows-x64.zip");
    build_zip_entries(
        &v3_zip,
        &[
            ("zenkai-desktop.exe", Some(b"MZ-v3-bad"), 0o755),
            ("libmpv-2.dll", Some(b"DLL-v3-bad"), 0o755),
            ("extra-v3.dll", Some(b"EXTRA-v3"), 0o755),
            ("renderer/", None, 0o755),
            (
                "renderer/index.html",
                Some(b"<html>win-v3-bad</html>"),
                0o644,
            ),
        ],
    );
    let manifest_v3 = SignedReleaseManifest {
        version: "1.2.2".into(),
        asset_name: "zenkai-desktop-rust-1.2.2-windows-x64.zip".into(),
        asset_url: "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.2.2/zenkai-desktop-rust-1.2.2-windows-x64.zip".into(),
        sha256: sha_file(&v3_zip),
        manifest_seq: 2,
        ..manifest_v2
    };
    let rolled =
        run_staged_archive_update_with_health_check(&v3_zip, &manifest_v3, &target_bin, |_| false)
            .unwrap();
    assert!(!rolled);
    assert_eq!(std::fs::read(&target_bin).unwrap(), b"MZ-v2");
    assert_eq!(std::fs::read(&dll_path).unwrap(), b"DLL-v2");
    assert!(
        !app_dir.join("extra-v3.dll").exists(),
        "newly added companion must be deleted on rollback"
    );
    assert!(app_dir.join("renderer/app-v2.js").is_file());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn archive_security_rejects_traversal_absolute_symlinks_spoofed_magic_and_bad_layouts() {
    let tmp = std::env::temp_dir().join(format!("zenkai_arch_sec_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app_dir = tmp.join("app");
    std::fs::create_dir_all(app_dir.join("renderer")).unwrap();
    let target_bin = app_dir.join(LINUX_EXE_NAME);
    std::fs::write(&target_bin, b"untouched-exe").unwrap();
    std::fs::write(
        app_dir.join("renderer/index.html"),
        b"<html>untouched</html>",
    )
    .unwrap();

    let escape_marker = tmp.join("pwned.txt");

    // 1. Raw tar.gz path traversal (`../pwned.txt`)
    let trav_tar = tmp.join("trav.tar.gz");
    build_raw_unsafe_tar_gz(
        &trav_tar,
        "../pwned.txt",
        tar::EntryType::Regular,
        None,
        b"owned",
    );
    let stage1 = tmp.join("stage1");
    assert!(
        extract_and_validate_archive(&trav_tar, &stage1, UpdatePackageFormat::TarGz, "linux")
            .is_err()
    );
    assert!(
        !escape_marker.exists(),
        "tar path traversal must never write outside staging"
    );

    // 2. Raw tar.gz absolute path (`/etc/evil`)
    let abs_tar = tmp.join("abs.tar.gz");
    build_raw_unsafe_tar_gz(
        &abs_tar,
        "/tmp/zenkai_abs_evil",
        tar::EntryType::Regular,
        None,
        b"owned",
    );
    assert!(extract_and_validate_archive(
        &abs_tar,
        &tmp.join("stage2"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    // 3. Raw tar.gz symlink escape (`zenkai-desktop-rust-linux-x64/evil` -> `/etc/passwd`)
    let sym_tar = tmp.join("sym.tar.gz");
    build_raw_unsafe_tar_gz(
        &sym_tar,
        &format!("{LINUX_PORTABLE_DIR_NAME}/evil"),
        tar::EntryType::Symlink,
        Some("/etc/passwd"),
        b"",
    );
    assert!(extract_and_validate_archive(
        &sym_tar,
        &tmp.join("stage3"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    // 4. Zip path traversal (`../pwned.txt`), backslash traversal (`a\..\pwned.txt`), and zip symlink
    let trav_zip = tmp.join("trav.zip");
    build_zip_entries(&trav_zip, &[("../pwned.txt", Some(b"owned"), 0o644)]);
    assert!(extract_and_validate_archive(
        &trav_zip,
        &tmp.join("stage4"),
        UpdatePackageFormat::Zip,
        "windows"
    )
    .is_err());
    assert!(
        !escape_marker.exists(),
        "zip path traversal must never write outside staging"
    );

    let backslash_zip = tmp.join("bs.zip");
    build_zip_entries(
        &backslash_zip,
        &[(r"a\..\pwned.txt", Some(b"owned"), 0o644)],
    );
    assert!(extract_and_validate_archive(
        &backslash_zip,
        &tmp.join("stage5"),
        UpdatePackageFormat::Zip,
        "windows"
    )
    .is_err());

    let sym_zip = tmp.join("sym.zip");
    build_zip_entries(
        &sym_zip,
        &[("zenkai-desktop.exe", Some(b"/etc/passwd"), 0o120777)],
    );
    assert!(extract_and_validate_archive(
        &sym_zip,
        &tmp.join("stage6"),
        UpdatePackageFormat::Zip,
        "windows"
    )
    .is_err());

    // 5. Spoofed format / magic mismatch (raw ELF/script handed to tar.gz extractor)
    let raw_fake = tmp.join("fake.tar.gz");
    std::fs::write(&raw_fake, b"#!/bin/sh\necho raw\n").unwrap();
    assert!(extract_and_validate_archive(
        &raw_fake,
        &tmp.join("stage7"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    // 6. Unexpected archive layouts: missing renderer/, missing index.html, wrong exe, legacy root,
    // flat layout, ambiguous extra top-level entry, stray top-level script.
    let root_dir = format!("{LINUX_PORTABLE_DIR_NAME}/");
    let exe_entry = format!("{LINUX_PORTABLE_DIR_NAME}/{LINUX_EXE_NAME}");
    let renderer_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/");
    let index_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/index.html");
    let other_exe_entry = format!("{LINUX_PORTABLE_DIR_NAME}/other-binary");

    let no_renderer_tar = tmp.join("no_renderer.tar.gz");
    build_tar_gz_entries(
        &no_renderer_tar,
        &[
            (root_dir.as_str(), None, 0o755),
            (exe_entry.as_str(), Some(b"exe"), 0o755),
        ],
    );
    assert!(extract_and_validate_archive(
        &no_renderer_tar,
        &tmp.join("stage8"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    let no_index_tar = tmp.join("no_index.tar.gz");
    let asset_only_entry = format!("{LINUX_PORTABLE_DIR_NAME}/renderer/app.js");
    build_tar_gz_entries(
        &no_index_tar,
        &[
            (root_dir.as_str(), None, 0o755),
            (exe_entry.as_str(), Some(b"exe"), 0o755),
            (renderer_entry.as_str(), None, 0o755),
            (asset_only_entry.as_str(), Some(b"console.log(1)"), 0o644),
        ],
    );
    assert!(extract_and_validate_archive(
        &no_index_tar,
        &tmp.join("stage8b"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    let wrong_exe_tar = tmp.join("wrong_exe.tar.gz");
    build_tar_gz_entries(
        &wrong_exe_tar,
        &[
            (root_dir.as_str(), None, 0o755),
            (other_exe_entry.as_str(), Some(b"exe"), 0o755),
            (renderer_entry.as_str(), None, 0o755),
            (index_entry.as_str(), Some(b"<html/>"), 0o644),
        ],
    );
    assert!(extract_and_validate_archive(
        &wrong_exe_tar,
        &tmp.join("stage9"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    // Legacy Electron-named root dir & binary MUST be rejected for Linux Rust OTA
    let legacy_root_tar = tmp.join("legacy_root.tar.gz");
    build_tar_gz_entries(
        &legacy_root_tar,
        &[
            ("zenkai-desktop-linux-x64/", None, 0o755),
            (
                &format!("zenkai-desktop-linux-x64/{LEGACY_LINUX_EXE_NAME}"),
                Some(b"exe"),
                0o755,
            ),
            ("zenkai-desktop-linux-x64/renderer/", None, 0o755),
            (
                "zenkai-desktop-linux-x64/renderer/index.html",
                Some(b"<html/>"),
                0o644,
            ),
        ],
    );
    let legacy_root_err = extract_and_validate_archive(
        &legacy_root_tar,
        &tmp.join("stage9b"),
        UpdatePackageFormat::TarGz,
        "linux",
    )
    .expect_err("legacy zenkai-desktop-linux-x64 root must be rejected");
    assert!(
        legacy_root_err
            .to_string()
            .contains(LINUX_PORTABLE_DIR_NAME),
        "err was: {legacy_root_err}"
    );

    // Wrong root dir containing Rust exe must also be rejected
    let wrong_root_tar = tmp.join("wrong_root.tar.gz");
    build_tar_gz_entries(
        &wrong_root_tar,
        &[
            ("wrong-root-dir/", None, 0o755),
            (
                &format!("wrong-root-dir/{LINUX_EXE_NAME}"),
                Some(b"exe"),
                0o755,
            ),
            ("wrong-root-dir/renderer/", None, 0o755),
            (
                "wrong-root-dir/renderer/index.html",
                Some(b"<html/>"),
                0o644,
            ),
        ],
    );
    assert!(extract_and_validate_archive(
        &wrong_root_tar,
        &tmp.join("stage9c"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    // Flat top-level Linux archive (missing required single root dir) must be rejected
    let flat_tar = tmp.join("flat.tar.gz");
    build_tar_gz_entries(
        &flat_tar,
        &[
            (LINUX_EXE_NAME, Some(b"exe"), 0o755),
            ("renderer/", None, 0o755),
            ("renderer/index.html", Some(b"<html/>"), 0o644),
        ],
    );
    assert!(extract_and_validate_archive(
        &flat_tar,
        &tmp.join("stage9d"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    // Ambiguous extra top-level file alongside valid root must be rejected
    let ambig_tar = tmp.join("ambig.tar.gz");
    build_tar_gz_entries(
        &ambig_tar,
        &[
            (root_dir.as_str(), None, 0o755),
            (exe_entry.as_str(), Some(b"exe"), 0o755),
            (renderer_entry.as_str(), None, 0o755),
            (index_entry.as_str(), Some(b"<html/>"), 0o644),
            ("extra.txt", Some(b"unexpected"), 0o644),
        ],
    );
    assert!(extract_and_validate_archive(
        &ambig_tar,
        &tmp.join("stage9e"),
        UpdatePackageFormat::TarGz,
        "linux"
    )
    .is_err());

    let stray_win_zip = tmp.join("stray.zip");
    build_zip_entries(
        &stray_win_zip,
        &[
            ("zenkai-desktop.exe", Some(b"MZ"), 0o755),
            ("payload.bat", Some(b"calc"), 0o755),
            ("renderer/", None, 0o755),
            ("renderer/index.html", Some(b"<html/>"), 0o644),
        ],
    );
    assert!(extract_and_validate_archive(
        &stray_win_zip,
        &tmp.join("stage10"),
        UpdatePackageFormat::Zip,
        "windows"
    )
    .is_err());

    // Original installation remains completely untouched
    assert_eq!(std::fs::read(&target_bin).unwrap(), b"untouched-exe");
    assert_eq!(
        std::fs::read(app_dir.join("renderer/index.html")).unwrap(),
        b"<html>untouched</html>"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn ed25519_signed_manifest_rejects_tamper_downgrade_wrong_platform_replay_and_substitution() {
    let tmp = std::env::temp_dir().join("zenkai_p82_ed25519_updater");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Ephemeral test-only signing keypair (private key never exists in src/ or shipped binaries)
    let signing_key = SigningKey::from_bytes(&[42u8; 32]);
    let verifying_key_b64 = B64.encode(signing_key.verifying_key().as_bytes());

    let artifact_bytes = b"#!/bin/sh\necho zenkai-v1.2.0\n";
    let artifact_sha = format!("{:x}", Sha256::digest(artifact_bytes));
    let staged_bin = tmp.join("zenkai-v1.2.0.bin");
    std::fs::write(&staged_bin, artifact_bytes).unwrap();

    let manifest = SignedReleaseManifest {
        version: "1.2.0".into(),
        target_os: "linux".into(),
        target_arch: "x86_64".into(),
        asset_name: "zenkai-desktop-1.2.0-linux-x86_64.tar.gz".into(),
        asset_url:
            "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.2.0/zenkai.tar.gz"
                .into(),
        package_format: None,
        sha256: artifact_sha.clone(),
        issued_at_unix: 1_700_000_000,
        expires_at_unix: 1_700_600_000,
        manifest_seq: 10,
    };
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    let sig_b64 = B64.encode(signing_key.sign(&manifest_bytes).to_bytes());

    // 1. Valid signed manifest + verified staged binary passes
    let verified = verify_signed_manifest_with_key(
        &manifest_bytes,
        &sig_b64,
        &verifying_key_b64,
        "1.1.1",
        "linux",
        "x86_64",
        1_700_100_000,
        9,
    )
    .unwrap();
    assert_eq!(verified.version, "1.2.0");
    verify_staged_binary_sha256(&staged_bin, &verified.sha256).unwrap();

    // 2. Unsigned / empty signature rejected (no digest-only bypass)
    assert!(verify_signed_manifest_with_key(
        &manifest_bytes,
        "",
        &verifying_key_b64,
        "1.1.1",
        "linux",
        "x86_64",
        1_700_100_000,
        9,
    )
    .is_err());

    // 3. Invalid signature rejected
    let mut bad_sig = sig_b64.clone();
    bad_sig.replace_range(0..4, "AAAA");
    assert!(verify_signed_manifest_with_key(
        &manifest_bytes,
        &bad_sig,
        &verifying_key_b64,
        "1.1.1",
        "linux",
        "x86_64",
        1_700_100_000,
        9,
    )
    .is_err());

    // 4. Modified manifest rejected
    let mut tampered = manifest.clone();
    tampered.asset_url = "https://evil.example/payload.tar.gz".into();
    let tampered_bytes = serde_json::to_vec(&tampered).unwrap();
    assert!(verify_signed_manifest_with_key(
        &tampered_bytes,
        &sig_b64,
        &verifying_key_b64,
        "1.1.1",
        "linux",
        "x86_64",
        1_700_100_000,
        9,
    )
    .is_err());

    // 5. Substituted binary rejected by SHA-256 check
    let sub_bin = tmp.join("evil.bin");
    std::fs::write(&sub_bin, b"evil binary payload").unwrap();
    assert!(verify_staged_binary_sha256(&sub_bin, &verified.sha256).is_err());

    // 6. Wrong platform rejected
    assert!(verify_signed_manifest_with_key(
        &manifest_bytes,
        &sig_b64,
        &verifying_key_b64,
        "1.1.1",
        "windows",
        "x86_64",
        1_700_100_000,
        9,
    )
    .is_err());

    // 7. Replayed manifest (manifest_seq <= last_seen_seq) rejected
    assert!(verify_signed_manifest_with_key(
        &manifest_bytes,
        &sig_b64,
        &verifying_key_b64,
        "1.1.1",
        "linux",
        "x86_64",
        1_700_100_000,
        10,
    )
    .is_err());

    // 8. Expired manifest rejected
    assert!(verify_signed_manifest_with_key(
        &manifest_bytes,
        &sig_b64,
        &verifying_key_b64,
        "1.1.1",
        "linux",
        "x86_64",
        1_700_700_000,
        9,
    )
    .is_err());

    // 9. Unauthorized downgrade rejected (1.2.0 <= 1.2.1)
    assert!(verify_signed_manifest_with_key(
        &manifest_bytes,
        &sig_b64,
        &verifying_key_b64,
        "1.2.1",
        "linux",
        "x86_64",
        1_700_100_000,
        9,
    )
    .is_err());

    let _ = std::fs::remove_dir_all(&tmp);
}
