use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use zenkai_core::validate_open_path;

pub const MAX_NOVEL_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovelChapter {
    pub index: usize,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedNovel {
    pub doc_id: String,
    pub title: String,
    pub chapters: Vec<NovelChapter>,
}

pub fn default_novel_roots(extra_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        roots.push(h.join("Downloads"));
        roots.push(h.join("Documents"));
        roots.push(h.join("Books"));
    }
    roots.push(std::env::temp_dir());
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    roots.extend(extra_roots.iter().cloned());
    roots
}

pub fn load_local_novel(path_str: &str, extra_roots: &[PathBuf]) -> Result<LoadedNovel> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        bail!("Enter a local .txt, .md, or .html novel file path");
    }
    let path = Path::new(trimmed);
    let roots = default_novel_roots(extra_roots);
    let safe_path = validate_open_path(path, &roots).map_err(|e| anyhow::anyhow!("{e}"))?;
    let ext = safe_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "txt" | "md" | "markdown" | "html" | "htm") {
        bail!("Unsupported novel format '.{ext}'. Supported: .txt, .md, .markdown, .html, .htm");
    }
    let meta = std::fs::metadata(&safe_path).context("Cannot stat novel file")?;
    if meta.len() > MAX_NOVEL_BYTES {
        bail!("Novel file exceeds 10 MiB safety limit");
    }
    let raw_bytes = std::fs::read(&safe_path).context("Failed reading novel file")?;
    if raw_bytes.len() as u64 > MAX_NOVEL_BYTES {
        bail!("Novel file exceeds 10 MiB safety limit");
    }
    let raw_text = String::from_utf8_lossy(&raw_bytes).into_owned();
    let normalized = if matches!(ext.as_str(), "html" | "htm") {
        strip_html_to_text(&raw_text)
    } else {
        sanitize_plain_text(&raw_text.replace("\r\n", "\n"))
    };
    let doc_id = safe_path.to_string_lossy().into_owned();
    let title = safe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Local Novel")
        .to_string();
    let chapters = split_novel_chapters(&normalized);
    if chapters.is_empty() {
        bail!("Novel file contains no readable text");
    }
    Ok(LoadedNovel {
        doc_id,
        title,
        chapters,
    })
}

fn sanitize_plain_text(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            c == '\n'
                || c == '\t'
                || (!c.is_control()
                    && !('\u{202A}'..='\u{202E}').contains(&c)
                    && !('\u{2066}'..='\u{2069}').contains(&c)
                    && c != '\u{200E}'
                    && c != '\u{200F}')
        })
        .collect()
}

fn find_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn find_closing_tag_end(bytes: &[u8], start: usize, tag_name: &[u8]) -> usize {
    let mut i = start;
    while i + 2 + tag_name.len() <= bytes.len() {
        if bytes[i] == b'<' && bytes[i + 1] == b'/' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j + tag_name.len() <= bytes.len()
                && bytes[j..j + tag_name.len()].eq_ignore_ascii_case(tag_name)
            {
                let mut k = j + tag_name.len();
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'>' {
                    return k + 1;
                }
            }
        }
        i += 1;
    }
    // Unclosed dangerous block (e.g. unclosed <script>): drop until EOF safely.
    bytes.len()
}

fn decode_entities_once(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input.as_bytes()[i] == b'&' {
            if let Some(semi_rel) = input[i..].find(';') {
                if semi_rel <= 12 {
                    let ent = &input[i + 1..i + semi_rel];
                    let decoded: Option<char> = match ent {
                        "nbsp" => Some(' '),
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                            u32::from_str_radix(&ent[2..], 16)
                                .ok()
                                .and_then(char::from_u32)
                                .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                        }
                        _ if ent.starts_with('#') => ent[1..]
                            .parse::<u32>()
                            .ok()
                            .and_then(char::from_u32)
                            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t'),
                        _ => None,
                    };
                    if let Some(ch) = decoded {
                        out.push(ch);
                        i += semi_rel + 1;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Pure text-only HTML extractor: removes comments, `<script>`, `<style>`, `<svg>`, `<iframe/>`,
/// `<noscript>`, `<object>`, `<embed>`, `<template>`, and `<head>` blocks (including unclosed blocks),
/// strips all tags & attributes (`onclick`, etc.), decodes entities once, and normalizes newlines.
pub fn strip_html_to_text(html: &str) -> String {
    let norm_in = html.replace("\r\n", "\n");
    let bytes = norm_in.as_bytes();
    let mut raw_text = String::with_capacity(bytes.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // HTML comment: <!-- ... -->
            if bytes[i..].starts_with(b"<!--") {
                if let Some(end_pos) = norm_in[i + 4..].find("-->") {
                    i = i + 4 + end_pos + 3;
                } else {
                    break;
                }
                continue;
            }
            if let Some(tag_end) = find_tag_end(bytes, i) {
                let inside = norm_in[i + 1..tag_end].trim_start();
                let closing = inside.starts_with('/');
                let name_slice = inside.trim_start_matches('/').trim_start();
                let name_end = name_slice
                    .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
                    .unwrap_or(name_slice.len());
                let tag_name = &name_slice[..name_end];
                let self_closing = inside.trim_end().ends_with('/');

                if !closing
                    && !self_closing
                    && matches!(
                        tag_name.to_ascii_lowercase().as_str(),
                        "script"
                            | "style"
                            | "noscript"
                            | "iframe"
                            | "object"
                            | "embed"
                            | "svg"
                            | "template"
                            | "head"
                    )
                {
                    i = find_closing_tag_end(bytes, tag_end + 1, tag_name.as_bytes());
                    continue;
                }

                if matches!(
                    tag_name.to_ascii_lowercase().as_str(),
                    "p" | "br"
                        | "div"
                        | "li"
                        | "tr"
                        | "blockquote"
                        | "section"
                        | "article"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                ) {
                    raw_text.push('\n');
                }
                i = tag_end + 1;
                continue;
            } else {
                // Malformed unclosed '<' at end of document or unclosed tag: skip to prevent raw tag injection
                break;
            }
        }

        if let Some(ch) = norm_in[i..].chars().next() {
            raw_text.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    let decoded = decode_entities_once(&raw_text);
    // Defense-in-depth (fuzz-found): single-pass entity decoding can turn
    // `&lt;`/`&#60;` back into a raw `<` in body text. The reader only ever
    // renders plain text, so strip residual angle brackets to keep the
    // "no markup in output" invariant. (The plain-text loader path is not
    // affected: there, '<' is legitimate novel text.)
    let decoded = decoded.replace(['<', '>'], "");
    sanitize_plain_text(&decoded)
}

fn is_chapter_heading(line: &str) -> Option<String> {
    let t = line.trim();
    if let Some(rest) = t.strip_prefix("# ").or_else(|| t.strip_prefix("## ")) {
        let heading = rest.trim();
        if !heading.is_empty() {
            return Some(heading.to_string());
        }
    }
    let low = t.to_ascii_lowercase();
    if (low.starts_with("chapter ") || low.starts_with("prologue") || low.starts_with("epilogue"))
        && t.len() <= 100
    {
        return Some(t.to_string());
    }
    None
}

pub fn split_novel_chapters(text: &str) -> Vec<NovelChapter> {
    let mut chapters: Vec<NovelChapter> = Vec::new();
    let mut current_title = "Chapter 1".to_string();
    let mut current_body = String::new();
    let mut saw_heading = false;

    for line in text.lines() {
        if let Some(heading) = is_chapter_heading(line) {
            if saw_heading || !current_body.trim().is_empty() {
                chapters.push(NovelChapter {
                    index: chapters.len(),
                    title: current_title.clone(),
                    body: current_body.trim().to_string(),
                });
                current_body.clear();
            }
            current_title = heading;
            saw_heading = true;
        } else {
            current_body.push_str(line);
            current_body.push('\n');
        }
    }
    if !current_body.trim().is_empty() || saw_heading {
        chapters.push(NovelChapter {
            index: chapters.len(),
            title: current_title,
            body: current_body.trim().to_string(),
        });
    }
    chapters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzz_artifact_single_decode_lt_and_nested_blocks_regression() {
        // Regression from the cargo-fuzz novel_parser campaign (2026-12-07):
        // crash-eb3f84d2fee5f1aa0d77b337718189f3f744b181 showed single-pass
        // entity decoding turned `&lt;`/`&gt;` back into raw angle brackets in
        // the HTML body output (raw-tag-like text could survive stripping).
        // The parser now strips residual '<'/'>' after decoding; these
        // assertions pin that hardening so it cannot silently regress.

        // 1. Single-encoded entity: decoded once, residual brackets removed.
        let single = strip_html_to_text("x&lt;script&gt;y()");
        assert_eq!(single, "xscripty()");

        // 2. Double-encoded: stays escaped, never becomes live markup.
        let double = strip_html_to_text("x&amp;lt;script&amp;gt;y()");
        assert_eq!(double, "x&lt;script&gt;y()");

        // 3. A real raw tag next to the decoded entity is still fully stripped.
        let mixed = strip_html_to_text("<b>bold</b>&lt;i&gt;tail");
        assert_eq!(mixed, "bolditail");

        // 4. No raw angle bracket may survive anywhere in HTML output.
        let hostile = strip_html_to_text("&#60;script&#62;alert(1)&#x3C;/script&#x3E;&lt;b&gt;");
        assert!(!hostile.contains('<') && !hostile.contains('>'));

        // 5. Chapter splitting on entity-decoded output stays well-formed.
        let chapters = split_novel_chapters(&strip_html_to_text(
            "<h1>Chapter 1: Names</h1><p>a &lt;b&gt; c</p><h1>Chapter 2: End</h1><p>d</p>",
        ));
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "Chapter 1: Names");
        assert_eq!(chapters[0].body, "a b c");
        assert_eq!(chapters[1].body, "d");
    }

    #[test]
    fn parses_markdown_and_adversarial_html_novels_safely() {
        let tmp = std::env::temp_dir().join("zenkai_novel_adv_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 1. Markdown chapter splitting + UTF-8 multi-byte characters
        let md_path = tmp.join("solo_test.md");
        std::fs::write(
            &md_path,
            "# Chapter 1: Awakening 「覚醒」\nFirst line.\n\n# Chapter 2: Gate\nSecond line.\n",
        )
        .unwrap();
        let novel = load_local_novel(md_path.to_str().unwrap(), &[]).unwrap();
        assert_eq!(novel.title, "solo_test");
        assert_eq!(novel.chapters.len(), 2);
        assert!(novel.chapters[0].title.contains("覚醒"));
        assert!(novel.chapters[1].body.contains("Second line."));

        // 2. Adversarial HTML: scripts, spaced closing tags, unclosed script, quoted '>', event handlers, svg, comments, entities
        let adv_html = tmp.join("adversarial.html");
        std::fs::write(
            &adv_html,
            "<!doctype html><html><head><title>Ignored</title><style>body{display:none}</style></head>\
            <body><!-- hidden <script> -->\
            <SCRIPT type=\"text/javascript\">steal();</SCRIPT   >\
            <svg onload=\"alert(1)\"><script>evilSvg()</script></svg>\
            <h1 title=\"a>b\" onclick=\"alert(1)\">Chapter 1: Clean Title</h1>\
            <p onmouseover=\"x()\">Safe &amp; Sound &#x2605; &#39;quoted&#39;</p>\
            <script>UNCLOSED_SCRIPT_MUST_DROP\n",
        )
        .unwrap();
        let hdoc = load_local_novel(adv_html.to_str().unwrap(), &[]).unwrap();
        let full = &hdoc.chapters[0].body;
        assert!(!full.contains("steal"));
        assert!(!full.contains("alert"));
        assert!(!full.contains("evilSvg"));
        assert!(!full.contains("UNCLOSED_SCRIPT"));
        assert!(!full.contains("b\" onclick"));
        assert!(!full.contains("Ignored"));
        assert!(full.contains("Safe & Sound ★ 'quoted'"));
        assert_eq!(hdoc.chapters[0].title, "Chapter 1: Clean Title");

        // 3. Invalid UTF-8 bytes handled cleanly without panic
        let bad_utf8 = tmp.join("latin1_ish.txt");
        let mut bytes = b"# Chapter 1\nValid text ".to_vec();
        bytes.extend_from_slice(&[0xFF, 0xFE, 0x80, b'\n']);
        std::fs::write(&bad_utf8, bytes).unwrap();
        let lossy = load_local_novel(bad_utf8.to_str().unwrap(), &[]).unwrap();
        assert!(lossy.chapters[0].body.contains("Valid text"));

        // 4. Oversized file (> 10 MiB) rejected
        let big_file = tmp.join("oversized.txt");
        {
            let f = std::fs::File::create(&big_file).unwrap();
            f.set_len(MAX_NOVEL_BYTES + 1024).unwrap();
        }
        assert!(load_local_novel(big_file.to_str().unwrap(), &[]).is_err());

        // 5. Disallowed extensions & outside-root boundary rejected
        let bad_ext = tmp.join("bad.exe");
        std::fs::write(&bad_ext, b"MZ").unwrap();
        assert!(load_local_novel(bad_ext.to_str().unwrap(), &[]).is_err());
        assert!(load_local_novel("/etc/passwd", &[]).is_err());

        // 6. Symlink escaping allowed root rejected
        #[cfg(unix)]
        {
            let link = tmp.join("symlink_escape.md");
            let _ = std::os::unix::fs::symlink("/etc/hosts", &link);
            assert!(load_local_novel(link.to_str().unwrap(), &[]).is_err());
        }

        // 7. Large multi-chapter document (~1.5 MB) parses cleanly
        let large_doc = tmp.join("large_webnovel.txt");
        let mut buf = String::with_capacity(1_600_000);
        for c in 1..=25 {
            buf.push_str(&format!("Chapter {c}: Arc {c}\n"));
            for _ in 0..400 {
                buf.push_str("The shadow hunter advanced cleanly through the gate.\n");
            }
        }
        std::fs::write(&large_doc, &buf).unwrap();
        let parsed_large = load_local_novel(large_doc.to_str().unwrap(), &[]).unwrap();
        assert_eq!(parsed_large.chapters.len(), 25);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fuzz_and_deep_nesting_and_entity_and_bidi_stress() {
        // 1. Deeply nested tags (500 levels) must not stack-overflow
        let mut nested = String::new();
        for _ in 0..500 {
            nested.push_str("<div><span>");
        }
        nested.push_str("Deep Core Text");
        for _ in 0..500 {
            nested.push_str("</span></div>");
        }
        let stripped_nested = strip_html_to_text(&nested);
        assert_eq!(stripped_nested.trim(), "Deep Core Text");

        // 2. Malformed entities & single-pass non-double-unescaping
        let ent = strip_html_to_text(
            "A &unknown; &; &#; &#999999999; &#xFFFFFFFF; &amp;lt;script&amp;gt; B",
        );
        assert!(ent.contains("&lt;script&gt;"));
        assert!(!ent.contains("<script>"));

        // 3. Unterminated comments, styles, and all Unicode bidi controls stripped
        let unterminated = strip_html_to_text(
            "Visible\u{202E}\u{2066}\u{200F}Text<!-- unterminated comment <script>x",
        );
        assert_eq!(unterminated, "VisibleText");
        let unterminated_style = strip_html_to_text("Keep<style>body{color:red");
        assert_eq!(unterminated_style, "Keep");

        // 4. Deterministic 500-case fuzz over malformed HTML byte/tag combinations
        let corpus = [
            "<",
            ">",
            "</script >",
            "<script>",
            "<style>",
            "<svg>",
            "<iframe ",
            "\"'",
            "<!--",
            "-->",
            "&lt;",
            "&amp;",
            "\x00",
            "\u{202E}",
            "hello ",
            "world",
        ];
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for case_idx in 0..500 {
            let mut sample = String::new();
            for _ in 0..24 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let piece = corpus[(state as usize >> 32) % corpus.len()];
                sample.push_str(piece);
            }
            let out = strip_html_to_text(&sample);
            assert!(
                !out.chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\t'),
                "control char leaked in fuzz case {case_idx}"
            );
            assert!(!out.contains('\u{202E}'));
            assert!(out.len() <= sample.len() + 64);
        }

        // 5. Path canonicalization traversal rejection
        let tmp = std::env::temp_dir().join("zenkai_novel_canon_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let traversal = format!("{}/../../../../etc/passwd", tmp.display());
        assert!(load_local_novel(&traversal, &[]).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
