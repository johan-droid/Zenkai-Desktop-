use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn parse_srt_timestamp_ms(ts: &str) -> Option<u64> {
    let clean = ts.trim().replace(',', ".");
    let mut parts = clean.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let s_part = parts.next()?;
    let (s, ms) = if let Some((sec, frac)) = s_part.split_once('.') {
        let s: u64 = sec.parse().ok()?;
        let frac_prefix: String = frac.chars().take(3).collect();
        let padded = format!("{frac_prefix:0<3}");
        let ms: u64 = padded.parse().ok()?;
        (s, ms)
    } else {
        (s_part.parse().ok()?, 0)
    };
    Some(((h * 3600 + m * 60 + s) * 1000) + ms)
}

pub fn parse_srt(raw: &str) -> Vec<SubtitleCue> {
    let normalized = raw.replace("\r\n", "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((s, e)) = lines[arrow_idx].split_once("-->") else {
            continue;
        };
        let (Some(start_ms), Some(end_ms)) = (
            parse_srt_timestamp_ms(s),
            parse_srt_timestamp_ms(e.split_whitespace().next().unwrap_or(e)),
        ) else {
            continue;
        };
        let text = strip_html_tags(&lines[arrow_idx + 1..].join("\n"));
        if !text.is_empty() {
            cues.push(SubtitleCue {
                start_ms,
                end_ms,
                text,
            });
        }
    }
    cues
}

fn parse_ass_timestamp_ms(ts: &str) -> Option<u64> {
    let clean = ts.trim();
    let mut parts = clean.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let s_part = parts.next()?;
    let (sec, cs) = s_part.split_once('.').unwrap_or((s_part, "0"));
    let s: u64 = sec.parse().ok()?;
    let cs_prefix: String = cs.chars().take(2).collect();
    let cs_val: u64 = format!("{cs_prefix:0<2}").parse().ok()?;
    Some(((h * 3600 + m * 60 + s) * 1000) + cs_val * 10)
}

pub fn parse_ass_dialogues(raw: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("Dialogue:") else {
            continue;
        };
        let fields: Vec<&str> = rest.splitn(10, ',').collect();
        if fields.len() < 10 {
            continue;
        }
        let (Some(start_ms), Some(end_ms)) = (
            parse_ass_timestamp_ms(fields[1]),
            parse_ass_timestamp_ms(fields[2]),
        ) else {
            continue;
        };
        // Strip ASS override tags `{...}` cleanly
        let mut plain = String::new();
        let mut in_brace = false;
        for ch in fields[9].replace("\\N", "\n").chars() {
            match ch {
                '{' => in_brace = true,
                '}' => in_brace = false,
                _ if !in_brace => plain.push(ch),
                _ => {}
            }
        }
        let text = plain.trim().to_string();
        if !text.is_empty() {
            cues.push(SubtitleCue {
                start_ms,
                end_ms,
                text,
            });
        }
    }
    cues
}
