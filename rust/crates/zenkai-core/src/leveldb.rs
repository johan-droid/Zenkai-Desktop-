//! Minimal read-only LevelDB store reader (log files + SSTables).
//!
//! Chromium persists `Local Storage` and `IndexedDB` in LevelDB directories
//! (`*.log` write-ahead logs and `*.ldb`/`*.sst` sorted-string tables). The
//! Electron-to-Rust migration must read these stores directly from the real
//! Chromium profile without opening the database with a live comparator, so
//! this module implements a forensic read-only scan:
//!
//! - `*.log`: LevelDB write-ahead log format (32 KiB blocks, CRC32C-protected
//!   fragmented records, write batches with sequence numbers).
//! - `*.ldb`: LevelDB table format (footer, index block, prefix-compressed
//!   restart-point blocks, optional Snappy compression).
//!
//! All files are merged last-writer-wins: `.ldb` files are applied first in
//! ascending file-number order, then `.log` files, then deletes remove keys.
//! This approximates LevelDB's internal ordering because later files always
//! carry newer records in a quiescent store, and the migration only ever reads
//! copies of quiescent (closed) profiles.
//!
//! Checksum failures and unsupported records are surfaced as warnings instead
//! of aborting the whole scan, so a partially torn-down profile still yields
//! the records that survived intact.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

/// One resolved key/value pair from a LevelDB store (deletes removed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelDbEntry {
    pub key: Vec<u8>,
    pub value: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct LevelDbScan {
    pub entries: Vec<LevelDbEntry>,
    pub warnings: Vec<String>,
    pub files_read: usize,
}

// ---------------------------------------------------------------------------
// CRC32C (Castagnoli), table-driven, with LevelDB's masking.
// ---------------------------------------------------------------------------

fn crc32c_table() -> &'static [u32; 256] {
    use std::sync::OnceLock;
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            let mut crc = i as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0x82F6_3B78
                } else {
                    crc >> 1
                };
            }
            *slot = crc;
        }
        table
    })
}

pub fn crc32c(data: &[u8]) -> u32 {
    let table = crc32c_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn unmask_crc(masked: u32) -> u32 {
    // LevelDB: mask(c) = ((c >> 15) | (c << 17)) + kMaskDelta, so
    // unmask(m) = ((m - kMaskDelta) >> 17) | ((m - kMaskDelta) << 15).
    masked.wrapping_sub(0xa282_ead8).rotate_left(15)
}

// ---------------------------------------------------------------------------
// Varints
// ---------------------------------------------------------------------------

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut shift = 0u32;
    let mut result = 0u64;
    loop {
        let b = *buf.get(*pos)?;
        *pos += 1;
        result |= u64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

// ---------------------------------------------------------------------------
// Log file reading
// ---------------------------------------------------------------------------

const LOG_BLOCK_SIZE: usize = 32_768;
const RECORD_HEADER_SIZE: usize = 7;
const REC_FULL: u8 = 1;
const REC_FIRST: u8 = 2;
const REC_MIDDLE: u8 = 3;
const REC_LAST: u8 = 4;

/// Owned variant that handles fragmented records without borrowing conflicts.
fn read_log_batches(data: &[u8], warnings: &mut Vec<String>, file_name: &str) -> Vec<Vec<u8>> {
    let mut batches: Vec<Vec<u8>> = Vec::new();
    let mut pos = 0usize;
    let mut fragment: Vec<u8> = Vec::new();
    while pos + RECORD_HEADER_SIZE <= data.len() {
        // Skip trailing garbage smaller than a header.
        let block_remaining = LOG_BLOCK_SIZE - (pos % LOG_BLOCK_SIZE);
        if block_remaining < RECORD_HEADER_SIZE {
            pos += block_remaining;
            continue;
        }
        let crc = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let length = u16::from_le_bytes([data[pos + 4], data[pos + 5]]) as usize;
        let rtype = data[pos + 6];
        pos += RECORD_HEADER_SIZE;
        if rtype == 0 && length == 0 && crc == 0 {
            // Zero padding to end of block.
            let block_offset = (pos / LOG_BLOCK_SIZE) * LOG_BLOCK_SIZE + LOG_BLOCK_SIZE;
            pos = block_offset;
            continue;
        }
        if pos + length > data.len() {
            warnings.push(format!("{file_name}: truncated record at offset {pos}"));
            break;
        }
        let payload = &data[pos..pos + length];
        pos += length;
        let mut crc_input = Vec::with_capacity(payload.len() + 1);
        crc_input.push(rtype);
        crc_input.extend_from_slice(payload);
        if unmask_crc(crc) != crc32c(&crc_input) {
            warnings.push(format!("{file_name}: CRC32C mismatch (record dropped)"));
            fragment.clear();
            continue;
        }
        match rtype {
            REC_FULL => {
                if !fragment.is_empty() {
                    warnings.push(format!("{file_name}: unexpected FULL mid-fragment"));
                    fragment.clear();
                }
                batches.push(payload.to_vec());
            }
            REC_FIRST => {
                fragment.clear();
                fragment.extend_from_slice(payload);
            }
            REC_MIDDLE => fragment.extend_from_slice(payload),
            REC_LAST => {
                fragment.extend_from_slice(payload);
                batches.push(std::mem::take(&mut fragment));
            }
            other => {
                warnings.push(format!("{file_name}: unknown record type {other}"));
                break;
            }
        }
    }
    batches
}

/// Applies one write batch (seq + count + entries) onto the key map.
fn apply_batch(
    batch: &[u8],
    map: &mut BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    warnings: &mut Vec<String>,
    file_name: &str,
) {
    if batch.len() < 12 {
        warnings.push(format!("{file_name}: short write batch dropped"));
        return;
    }
    let count = u32::from_le_bytes([batch[8], batch[9], batch[10], batch[11]]);
    let mut pos = 12usize;
    for _ in 0..count {
        let Some(etype) = batch.get(pos).copied() else {
            warnings.push(format!("{file_name}: truncated write batch entry"));
            return;
        };
        pos += 1;
        let Some(klen) = read_varint(batch, &mut pos) else {
            warnings.push(format!("{file_name}: truncated key varint"));
            return;
        };
        let (klen, ok) = (
            klen as usize,
            klen as usize <= batch.len().saturating_sub(pos),
        );
        if !ok {
            warnings.push(format!("{file_name}: key length out of bounds"));
            return;
        }
        let key = batch[pos..pos + klen].to_vec();
        pos += klen;
        if etype == 1 {
            let Some(vlen) = read_varint(batch, &mut pos) else {
                warnings.push(format!("{file_name}: truncated value varint"));
                return;
            };
            let vlen = vlen as usize;
            if vlen > batch.len().saturating_sub(pos) {
                warnings.push(format!("{file_name}: value length out of bounds"));
                return;
            }
            let value = batch[pos..pos + vlen].to_vec();
            pos += vlen;
            map.insert(key, Some(value));
        } else if etype == 0 {
            map.remove(&key);
        } else {
            warnings.push(format!("{file_name}: unknown batch entry type {etype}"));
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// SSTable (.ldb / .sst) reading
// ---------------------------------------------------------------------------

const TABLE_MAGIC: u64 = 0xdb47_7524_8b80_fb57;
const BLOCK_TRAILER_SIZE: usize = 5;

fn read_block(
    data: &[u8],
    offset: usize,
    length: usize,
    warnings: &mut Vec<String>,
    file_name: &str,
) -> Option<Vec<u8>> {
    if offset + length + BLOCK_TRAILER_SIZE > data.len() {
        warnings.push(format!("{file_name}: block out of bounds"));
        return None;
    }
    let raw = &data[offset..offset + length];
    let ctype = data[offset + length];
    let stored = u32::from_le_bytes([
        data[offset + length + 1],
        data[offset + length + 2],
        data[offset + length + 3],
        data[offset + length + 4],
    ]);
    if unmask_crc(stored) != crc32c(raw)
        && unmask_crc(stored) != crc32c(&data[offset..offset + length + 1])
    {
        warnings.push(format!("{file_name}: block CRC32C mismatch at {offset}"));
        return None;
    }
    match ctype {
        0 => Some(raw.to_vec()),
        1 => {
            let mut decoder = snap::raw::Decoder::new();
            match decoder.decompress_vec(raw) {
                Ok(decoded) => Some(decoded),
                Err(e) => {
                    warnings.push(format!("{file_name}: snappy decompression failed: {e}"));
                    None
                }
            }
        }
        other => {
            warnings.push(format!(
                "{file_name}: unsupported block compression {other}"
            ));
            None
        }
    }
}

/// Emits (key, value) entries from a data or index block, skipping the restart
/// array and handling prefix compression.
fn iter_block_entries(block: &[u8], mut f: impl FnMut(&[u8], &[u8])) -> Result<(), String> {
    if block.len() < 4 {
        return Err("block too small".into());
    }
    // Restart array offset is stored in the last 4 bytes.
    let restarts_off = block.len() - 4;
    let limit = usize::try_from(u32::from_le_bytes([
        block[restarts_off],
        block[restarts_off + 1],
        block[restarts_off + 2],
        block[restarts_off + 3],
    ]))
    .unwrap_or(block.len());
    if limit >= restarts_off {
        return Err("invalid restart offset".into());
    }
    let mut pos = 0usize;
    let mut last_key: Vec<u8> = Vec::new();
    while pos < limit {
        let Some(shared) = read_varint(block, &mut pos) else {
            break;
        };
        let Some(non_shared) = read_varint(block, &mut pos) else {
            break;
        };
        let Some(value_len) = read_varint(block, &mut pos) else {
            break;
        };
        let (shared, non_shared, value_len) =
            (shared as usize, non_shared as usize, value_len as usize);
        if shared > last_key.len()
            || non_shared > limit.saturating_sub(pos)
            || value_len > limit.saturating_sub(pos + non_shared)
        {
            return Err(format!("corrupt block entry at {pos}"));
        }
        last_key.truncate(shared);
        last_key.extend_from_slice(&block[pos..pos + non_shared]);
        pos += non_shared;
        let value = &block[pos..pos + value_len];
        pos += value_len;
        f(&last_key, value);
    }
    Ok(())
}

fn read_table_file(
    data: &[u8],
    map: &mut BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    warnings: &mut Vec<String>,
    file_name: &str,
) {
    if data.len() < 48 || {
        let magic = u64::from_le_bytes([
            data[data.len() - 8],
            data[data.len() - 7],
            data[data.len() - 6],
            data[data.len() - 5],
            data[data.len() - 4],
            data[data.len() - 3],
            data[data.len() - 2],
            data[data.len() - 1],
        ]);
        magic != TABLE_MAGIC
    } {
        warnings.push(format!(
            "{file_name}: not a leveldb table (bad footer/magic)"
        ));
        return;
    }
    let footer = &data[data.len() - 48..data.len() - 8];
    let mut pos = 0usize;
    let Some(_) = read_varint(footer, &mut pos) else {
        warnings.push(format!("{file_name}: corrupt footer"));
        return;
    };
    // Re-read properly: metaindex handle = two varints (offset, size).
    let mut fpos = 0usize;
    let Some(meta_off) = read_varint(footer, &mut fpos) else {
        return;
    };
    let Some(meta_len) = read_varint(footer, &mut fpos) else {
        return;
    };
    let Some(index_off) = read_varint(footer, &mut fpos) else {
        return;
    };
    let Some(index_len) = read_varint(footer, &mut fpos) else {
        return;
    };
    let _ = (meta_off, meta_len); // metaindex carries no user data we need.
    let Some(index_block) = read_block(
        data,
        index_off as usize,
        index_len as usize,
        warnings,
        file_name,
    ) else {
        return;
    };
    // Collect data block handles from the index first, then read each block
    // (keeps the warnings borrow outside of the entry callbacks).
    let mut handles: Vec<(u64, u64)> = Vec::new();
    if let Err(e) = iter_block_entries(&index_block, |_key, value| {
        let mut vpos = 0usize;
        if let (Some(off), Some(len)) =
            (read_varint(value, &mut vpos), read_varint(value, &mut vpos))
        {
            handles.push((off, len));
        }
    }) {
        warnings.push(format!("{file_name}: index block: {e}"));
        return;
    }
    for (off, len) in handles {
        if let Some(block) = read_block(data, off as usize, len as usize, warnings, file_name) {
            if let Err(e) = iter_block_entries(&block, |k, v| {
                map.insert(k.to_vec(), Some(v.to_vec()));
            }) {
                warnings.push(format!("{file_name}: data block at {off}: {e}"));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Directory scanning
// ---------------------------------------------------------------------------

fn file_number(name: &str) -> u64 {
    name.split('.')
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Scans a Chromium LevelDB directory (`Local Storage/leveldb` or an
/// `IndexedDB/*_0.indexeddb.leveldb`) read-only and resolves the final
/// key/value state across `*.ldb` and `*.log` files.
pub fn scan_directory(dir: &Path) -> Result<LevelDbScan> {
    let mut scan = LevelDbScan::default();
    let mut map: BTreeMap<Vec<u8>, Option<Vec<u8>>> = BTreeMap::new();

    let mut tables: Vec<(u64, std::path::PathBuf)> = Vec::new();
    let mut logs: Vec<(u64, std::path::PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".ldb") || lower.ends_with(".sst") {
            tables.push((file_number(&name), entry.path()));
        } else if lower.ends_with(".log") {
            logs.push((file_number(&name), entry.path()));
        }
    }
    tables.sort_by_key(|(n, _)| *n);
    logs.sort_by_key(|(n, _)| *n);

    for (num, path) in tables {
        match std::fs::read(&path) {
            Ok(data) => {
                scan.files_read += 1;
                read_table_file(&data, &mut map, &mut scan.warnings, &format!("{num}.ldb"));
            }
            Err(e) => scan.warnings.push(format!("{}.ldb unreadable: {e}", num)),
        }
    }
    for (num, path) in logs {
        match std::fs::read(&path) {
            Ok(data) => {
                scan.files_read += 1;
                for batch in read_log_batches(&data, &mut scan.warnings, &format!("{num}.log")) {
                    apply_batch(&batch, &mut map, &mut scan.warnings, &format!("{num}.log"));
                }
            }
            Err(e) => scan.warnings.push(format!("{}.log unreadable: {e}", num)),
        }
    }

    scan.entries = map
        .into_iter()
        .filter_map(|(k, v)| v.map(|value| LevelDbEntry { key: k, value }))
        .collect();
    Ok(scan)
}
