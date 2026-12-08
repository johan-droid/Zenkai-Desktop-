use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zenkai_api::anime_stream::resolve_api_relative_url;
use zenkai_api::safe_http_client;
use zenkai_core::{
    assert_safe_url, safe_join_within, sanitize_filename, validate_external_url, validate_open_path,
};

#[test]
fn blocks_unsafe_schemes_private_ipv4_ipv6_and_metadata_endpoints() {
    let bad_urls = [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "ftp://example.com/file.mp4",
        "http://127.0.0.1:8080/api",
        "http://localhost:3000/",
        "http://0.0.0.0/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://10.0.0.1/admin",
        "http://172.16.0.5/internal",
        "http://192.168.1.1/router",
        "http://169.254.169.254/latest/meta-data/",
        "http://[fe80::1]/link-local",
        "http://[fc00::1]/ula",
        "not a valid url",
    ];
    for u in bad_urls {
        assert!(
            validate_external_url(u).is_err(),
            "validate_external_url MUST reject: {u}"
        );
    }

    // Confirm resolve_api_relative_url never disguises explicit schemes under https://zenkaii.pages.dev
    for scheme in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/plain,x",
    ] {
        let rewritten = resolve_api_relative_url("https://zenkaii.pages.dev", scheme);
        assert!(
            validate_external_url(&rewritten).is_err(),
            "resolved URL must still fail validation for: {scheme}"
        );
    }
}

#[test]
fn assert_safe_url_blocks_private_targets_and_redirect_hops_and_timeouts() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        for target in [
            "http://127.0.0.1/test",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/test",
        ] {
            assert!(
                assert_safe_url(target).await.is_err(),
                "assert_safe_url must reject {target}"
            );
        }

        // Redirects to private/metadata IPs must be aborted by safe_http_client redirect policy
        for loc in [
            "http://127.0.0.1/secret",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/admin",
            "http://[::1]/loopback",
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let loc_s = loc.to_string();
            let srv = tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let resp = format!(
                        "HTTP/1.1 302 Found\r\nLocation: {loc_s}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });
            let client = safe_http_client(3).unwrap();
            let res = client.get(format!("http://{addr}/probe")).send().await;
            assert!(res.is_err(), "redirect to {loc} must fail");
            srv.abort();
        }
    });
}

#[test]
fn path_traversal_and_malicious_filenames_are_blocked() {
    let base = std::env::temp_dir().join("zenkai_sec_dl_root");
    let _ = std::fs::create_dir_all(&base);
    let canon_base = base.canonicalize().unwrap();

    // safe_join_within neutralizes traversal characters and enforces root containment
    let p1 = safe_join_within(&base, "../../etc/passwd").unwrap();
    assert!(p1.starts_with(&canon_base));
    let p2 = safe_join_within(&base, "/abs/path.mp4").unwrap();
    assert!(p2.starts_with(&canon_base));

    // validate_open_path rejects outside-root traversal and executable extensions
    assert!(validate_open_path(
        std::path::Path::new("/etc/passwd"),
        std::slice::from_ref(&base)
    )
    .is_err());
    let evil_sh = base.join("payload.sh");
    std::fs::write(&evil_sh, "#!/bin/sh\n").unwrap();
    assert!(validate_open_path(&evil_sh, std::slice::from_ref(&base)).is_err());

    #[cfg(unix)]
    {
        let link = base.join("escape_link.txt");
        let _ = std::os::unix::fs::symlink("/etc/hosts", &link);
        assert!(validate_open_path(&link, std::slice::from_ref(&base)).is_err());
    }

    let clean = sanitize_filename("../bad\\name?.mp4");
    assert!(!clean.contains(".."));
    assert!(!clean.contains('/'));
    assert!(!clean.contains('\\'));
    let _ = std::fs::remove_dir_all(&base);
}
