#![no_main]

//! Coverage-guided fuzz target for the Zenkai novel parser.
//!
//! Fuzzed surface (all inside `zenkai_ui::novel`):
//!   1. `strip_html_to_text`   — on the raw fuzz bytes (lossy UTF-8, exactly
//!      like `load_local_novel`'s `String::from_utf8_lossy`).
//!   2. `split_novel_chapters` — on the stripped output.
//!   3. The path-canonicalization *guard logic* of `load_local_novel`
//!      (`canonicalize` + `starts_with` + extension whitelist), mirrored here
//!      against a per-process temp sandbox. The fuzzer can never read or write
//!      anything outside `std::env::temp_dir()/zenkai_novel_fuzz_sandbox_<pid>`:
//!     absolute candidates are rejected before `Path::join`, and `fs::read` is
//!      only reachable after the candidate canonically resolves inside the
//!      sandbox root (mirroring `validate_open_path`).

use libfuzzer_sys::fuzz_target;
use std::path::PathBuf;
use std::sync::OnceLock;

use zenkai_ui::novel::{split_novel_chapters, strip_html_to_text, NovelChapter};

/// One sandbox root per process, created lazily on first use.
fn sandbox_root() -> &'static PathBuf {
    static SANDBOX: OnceLock<PathBuf> = OnceLock::new();
    SANDBOX.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!(
            "zenkai_novel_fuzz_sandbox_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fuzz sandbox");
        // Files the path-guard fuzzer can legitimately resolve to.
        std::fs::write(
            dir.join("cur.html"),
            "<h1>Chapter 1: Seed</h1><p>Sandbox &amp; body &#x2605;</p>",
        )
        .expect("seed sandbox html");
        std::fs::write(dir.join("cur.txt"), "Chapter 1: Seed\nSandbox body.\n")
            .expect("seed sandbox txt");
        std::fs::create_dir_all(dir.join("sub")).expect("seed sandbox subdir");
        std::fs::write(dir.join("sub/inner.md"), "# Chapter 1\nInner body.\n")
            .expect("seed sandbox md");
        // Symlink-style escape attempt: canonicalize must resolve this outside
        // the sandbox and the starts_with guard must reject it (same check the
        // real `validate_open_path` performs).
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink("/etc/hosts", dir.join("escape_link"));
        }
        dir
    })
}

/// Hard invariants every parser output must uphold.
fn assert_text_invariants(text: &str, chapters: &[NovelChapter]) {
    assert!(
        !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t'),
        "control character leaked into stripped output"
    );
    for c in text.chars() {
        assert!(
            !matches!(c as u32, 0x202A..=0x202E | 0x2066..=0x2069 | 0x200E | 0x200F),
            "bidi/override character leaked into stripped output: U+{:04X}",
            c as u32
        );
    }
    for (idx, ch) in chapters.iter().enumerate() {
        assert_eq!(ch.index, idx, "chapter index out of order");
        // Note: literal '<' in chapter bodies is legal (entity-decoded `&lt;`
        // in the HTML branch, raw '<' in plain-text files); the HTML branch
        // enforces the no-raw-tag-derived-'<' invariant in run_html_pipeline.
    }
}

fn run_plain_text_pipeline(raw: &str) {
    // Mirrors the non-HTML branch of load_local_novel: CRLF normalize, then the
    // same control/bidi filter semantics as the private `sanitize_plain_text`.
    let normalized = raw.replace("\r\n", "\n");
    let sanitized: String = normalized
        .chars()
        .filter(|&c| {
            c == '\n'
                || c == '\t'
                || (!c.is_control()
                    && !('\u{202A}'..='\u{202E}').contains(&c)
                    && !('\u{2066}'..='\u{2069}').contains(&c)
                    && c != '\u{200E}'
                    && c != '\u{200F}')
        })
        .collect();
    assert_text_invariants(&sanitized, &split_novel_chapters(&sanitized));
}

/// Counts entity encodings of '<' in the input (&lt;, &#60;, &#x3C; variants).
/// strip_html_to_text decodes entities exactly once, so every literal '<' in
/// its output must come from one of these — never from a raw tag surviving.
fn count_lt_entities(html: &str) -> usize {
    let b = html.as_bytes();
    let mut n = 0usize;
    for i in 0..b.len() {
        if b[i] != b'&' {
            continue;
        }
        let rest = &b[i + 1..];
        let semi = match rest.iter().position(|&c| c == b';') {
            Some(s) if s <= 12 => s,
            _ => continue,
        };
        let ent = &rest[..semi];
        let ok = ent == b"lt"
            || ent == b"#60"
            || ent == b"#X3c"
            || ent == b"#X3C"
            || ent == b"#x3c"
            || ent == b"#x3C";
        if ok {
            n += 1;
        }
    }
    n
}

fn run_html_pipeline(raw: &str) {
    let lt_budget = count_lt_entities(raw);
    let text = strip_html_to_text(raw);
    let chapters = split_novel_chapters(&text);
    assert_text_invariants(&text, &chapters);
    let raw_lt = text.matches('<').count();
    assert!(
        raw_lt <= lt_budget,
        "raw tag-derived '<' survived stripping: {} '<' in output but only {} entity sources",
        raw_lt,
        lt_budget
    );
}

fuzz_target!(|data: &[u8]| {
    // ---- Part 1: parser fuzzing on arbitrary bytes (lossy, like the loader).
    let html = String::from_utf8_lossy(data);
    run_html_pipeline(&html);

    // ---- Part 2: path-canonicalization guard, sandboxed.
    // Input encoding: "<relative path>\x00<unused content>" (content kept for
    // corpus readability; sandbox file contents are seeded once at startup).
    let (path_bytes, _content_bytes) = match data.iter().position(|&b| b == 0) {
        Some(pos) => (&data[..pos], &data[pos + 1..]),
        None => (data, &b""[..]),
    };
    let rel = String::from_utf8_lossy(path_bytes);
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return;
    }
    // Reject absolute candidates *before* joining: `Path::join` with an
    // absolute path would replace the sandbox root entirely. The real loader
    // feeds absolute paths through canonicalize, but the fuzzer must never
    // resolve anything outside the temp sandbox.
    let tb = trimmed.as_bytes();
    if tb[0] == b'/' || tb[0] == b'\\' || (tb.len() >= 2 && tb[1] == b':') {
        return;
    }

    let sandbox = sandbox_root();
    let candidate: PathBuf = sandbox.join(trimmed);
    // Mirror validate_open_path: canonicalize + starts_with against the root.
    let sandbox_canonical = match sandbox.canonicalize() {
        Ok(c) => c,
        Err(_) => return,
    };
    let canonical = match candidate.canonicalize() {
        Ok(c) => c,
        Err(_) => return, // nonexistent path: real loader errors out too
    };
    if !canonical.starts_with(&sandbox_canonical) {
        // Traversal / symlink escape correctly rejected. Nothing outside the
        // sandbox is ever read or written past this point.
        return;
    }
    let ext = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "txt" | "md" | "markdown" | "html" | "htm") {
        return;
    }
    // Only now, proven inside the sandbox, may we touch the filesystem.
    if let Ok(bytes) = std::fs::read(&canonical) {
        let raw = String::from_utf8_lossy(&bytes).into_owned();
        if matches!(ext.as_str(), "html" | "htm") {
            run_html_pipeline(&raw);
        } else {
            run_plain_text_pipeline(&raw);
        }
    }
});
