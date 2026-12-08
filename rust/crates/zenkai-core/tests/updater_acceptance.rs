use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256, Sha512};
use std::process::Command;
use zenkai_core::security::{verify_sha256_hex, verify_sha512_base64};
use zenkai_core::storage::{Storage, WatchlistItem};
use zenkai_core::updater::{
    can_install_update_now, download_and_verify_update, run_staged_update_with_health_check,
    stage_and_activate_update, verify_signed_manifest_with_key, verify_staged_binary_sha256,
    SignedReleaseManifest,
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
