//! Decoders for Chromium's on-disk web storage formats.
//!
//! Electron renderer state (`zk:*` localStorage keys, the `zenkai_offline`
//! IndexedDB database) lives in Chromium-owned LevelDB stores inside the
//! profile directory. This module decodes them read-only:
//!
//! - **Local Storage** (`Local Storage/leveldb`): data keys are
//!   `_<origin>\x00\x01<key>`; values are prefixed `\x00` (UTF-16LE) or
//!   `\x01` (Latin-1). Format verified against Chromium's
//!   `components/services/storage/dom_storage` behaviour (M125).
//! - **IndexedDB** (`IndexedDB/<origin>_0.indexeddb.leveldb`): the LevelDB
//!   key schema from Chromium's `content/browser/indexed_db` leveldb coding
//!   (KeyPrefix sizes byte, global metadata, DatabaseNameKey, object store
//!   metadata, `ObjectStoreDataKey` records), with values stored as
//!   `<varint record version>` + Blink `SerializedScriptValue`
//!   (wire version 21 trailer-offset header + V8 ValueSerializer tags).
//!
//! Anything not understood is reported per-record instead of being silently
//! dropped, so the migration report can enumerate unsupported records.

use crate::leveldb;
use anyhow::{Context, Result};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::Path;

/// One decoded Chromium Local Storage entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalStorageEntry {
    pub origin: String,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Default)]
pub struct LocalStorageScan {
    pub entries: Vec<LocalStorageEntry>,
    pub meta_records: usize,
    pub malformed_records: usize,
    pub warnings: Vec<String>,
    pub files_read: usize,
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn decode_utf16be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_be_bytes(*c))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Reads and decodes all Local Storage entries from a `Local Storage/leveldb`
/// directory. Data keys (`_<origin>\x00\x01<key>`) are decoded; Chromium meta
/// keys (`META:*`, `METAACCESS:*`, `VERSION`, ...) are counted separately.
pub fn read_local_storage(dir: &Path) -> Result<LocalStorageScan> {
    let scan = leveldb::scan_directory(dir)?;
    let mut out = LocalStorageScan {
        files_read: scan.files_read,
        warnings: scan.warnings,
        ..Default::default()
    };
    for entry in scan.entries {
        if !entry.key.starts_with(b"_") {
            out.meta_records += 1;
            continue;
        }
        let Some(sep) = entry.key.windows(2).position(|w| w == [0x00, 0x01]) else {
            out.meta_records += 1;
            continue;
        };
        let origin = String::from_utf8_lossy(&entry.key[1..sep]).to_string();
        let key = String::from_utf8_lossy(&entry.key[sep + 2..]).to_string();
        let value = match entry.value.first() {
            Some(0x00) => decode_utf16le(&entry.value[1..]),
            Some(0x01) => decode_latin1(&entry.value[1..]),
            _ => {
                out.malformed_records += 1;
                out.warnings.push(format!(
                    "localStorage key '{key}': unknown value encoding prefix {:?}",
                    entry.value.first()
                ));
                continue;
            }
        };
        out.entries.push(LocalStorageEntry { origin, key, value });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// IndexedDB
// ---------------------------------------------------------------------------

/// An IndexedDB object-store record decoded from the backing store.
#[derive(Debug, Clone)]
pub struct IdbRecord {
    pub database: String,
    pub store: String,
    pub key: Json,
    pub value: Json,
}

#[derive(Debug, Default)]
pub struct IndexedDbScan {
    pub records: Vec<IdbRecord>,
    pub metadata_records: usize,
    pub internal_scope_records: usize,
    pub unsupported_records: Vec<String>,
    pub warnings: Vec<String>,
    pub files_read: usize,
}

/// Suffix byte constants from Chromium `indexed_db_leveldb_coding.cc`.
const K_SCHEMA_VERSION_TYPE: u8 = 0;
const K_MAX_DATABASE_ID_TYPE: u8 = 1;
const K_DATA_VERSION_TYPE: u8 = 2;
const K_DATABASE_NAME_TYPE: u8 = 201;
const K_OBJECT_STORE_META_TYPE: u8 = 50;
const K_INDEX_META_TYPE: u8 = 100;
const K_OBJECT_STORE_FREE_LIST_TYPE: u8 = 150;
const K_INDEX_FREE_LIST_TYPE: u8 = 151;
const K_OBJECT_STORE_NAMES_TYPE: u8 = 200;
const K_OBJECT_STORE_DATA_INDEX_ID: i64 = 1;
const K_EXISTS_ENTRY_INDEX_ID: i64 = 2;
const K_BLOB_ENTRY_INDEX_ID: i64 = 3;

/// KeyPrefix first-byte layout: sizes of database/object-store/index ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyPrefix {
    database_id: i64,
    object_store_id: i64,
    index_id: i64,
}

fn decode_key_prefix(key: &[u8]) -> Option<(KeyPrefix, usize)> {
    let first = *key.first()?;
    let db_bytes = ((first >> 5) & 0x7) as usize + 1;
    let os_bytes = ((first >> 2) & 0x7) as usize + 1;
    let idx_bytes = (first & 0x3) as usize + 1;
    if key.len() < 1 + db_bytes + os_bytes + idx_bytes {
        return None;
    }
    let read_le = |off: usize, len: usize| -> i64 {
        let mut v: i64 = 0;
        for (i, b) in key[off..off + len].iter().enumerate() {
            v |= i64::from(*b) << (8 * i);
        }
        v
    };
    let p = KeyPrefix {
        database_id: read_le(1, db_bytes),
        object_store_id: read_le(1 + db_bytes, os_bytes),
        index_id: read_le(1 + db_bytes + os_bytes, idx_bytes),
    };
    Some((p, 1 + db_bytes + os_bytes + idx_bytes))
}

fn decode_varint(buf: &[u8], pos: &mut usize) -> Option<i64> {
    let mut shift = 0u32;
    let mut result: i64 = 0;
    loop {
        let b = *buf.get(*pos)?;
        *pos += 1;
        result |= i64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// Encoded user-key (IDBKey) decoding: strings (type 1) and numbers (type 3).
fn decode_idb_key(key: &[u8], pos: &mut usize) -> Option<Json> {
    let tag = *key.get(*pos)?;
    *pos += 1;
    match tag {
        1 => {
            let chars = decode_varint(key, pos)? as usize;
            let end = (*pos).checked_add(chars.checked_mul(2)?)?;
            if end > key.len() {
                return None;
            }
            let s = decode_utf16be(&key[*pos..end]);
            *pos = end;
            Some(Json::String(s))
        }
        3 => {
            let end = *pos + 8;
            if end > key.len() {
                return None;
            }
            let d = f64::from_le_bytes(key[*pos..end].try_into().ok()?);
            *pos = end;
            serde_json::Number::from_f64(d).map(Json::Number)
        }
        _ => None,
    }
}

/// Blink `SerializedScriptValue` + V8 `ValueSerializer` decoding (subset
/// covering plain JS data: objects, arrays, strings, numbers, dates, bools).
struct SsvReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> SsvReader<'a> {
    fn tag(&mut self) -> Option<u8> {
        // Padding bytes (0x00) are ignorable.
        while let Some(&0x00) = self.buf.get(self.pos) {
            self.pos += 1;
        }
        let t = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn varint_u32(&mut self) -> Option<u64> {
        let mut shift = 0u32;
        let mut result = 0u64;
        loop {
            let b = *self.buf.get(self.pos)?;
            self.pos += 1;
            result |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Some(result);
            }
            shift += 7;
            if shift > 47 {
                return None;
            }
        }
    }

    fn zigzag_i32(&mut self) -> Option<i64> {
        let v = self.varint_u32()?;
        Some(((v >> 1) as i64) ^ -((v & 1) as i64))
    }

    fn f64_host(&mut self) -> Option<f64> {
        let end = self.pos.checked_add(8)?;
        if end > self.buf.len() {
            return None;
        }
        let d = f64::from_le_bytes(self.buf[self.pos..end].try_into().ok()?);
        self.pos = end;
        Some(d)
    }

    fn number(&mut self, d: f64) -> Option<Json> {
        serde_json::Number::from_f64(d).map(Json::Number)
    }

    fn read_value(&mut self) -> Option<Result<Json, String>> {
        let tag = self.tag()?;
        let value = match tag {
            0x30 => Json::Null,                                         // null
            0x5F => Json::Null,                                         // undefined
            0x54 => Json::Bool(true),                                   // true
            0x46 => Json::Bool(false),                                  // false
            0x49 => self.zigzag_i32().map(|v| Json::Number(v.into()))?, // int32
            0x55 => self.varint_u32().map(|v| Json::Number(v.into()))?, // uint32
            0x4E => self.f64_host().and_then(|d| self.number(d))?,      // double
            0x44 => self.f64_host().and_then(|d| self.number(d))?,      // date (epoch millis)
            0x22 => {
                // one-byte string
                let len = self.varint_u32()? as usize;
                if self.pos.checked_add(len)? > self.buf.len() {
                    return None;
                }
                let s = String::from_utf8_lossy(&self.buf[self.pos..self.pos + len]).to_string();
                self.pos += len;
                Json::String(s)
            }
            0x63 => {
                // Two-byte string: V8's WriteTwoByteString writes the BYTE
                // length (chars.length() * 2), data as host-endianness UTF-16.
                let byte_len = self.varint_u32()? as usize;
                if self.pos.checked_add(byte_len)? > self.buf.len() {
                    return None;
                }
                let s = decode_utf16le(&self.buf[self.pos..self.pos + byte_len]);
                self.pos += byte_len;
                Json::String(s)
            }
            0x6F => {
                // JS object: key/value pairs until kEndJSObject ('{').
                let mut map = serde_json::Map::new();
                loop {
                    let inner = self.tag()?;
                    if inner == 0x7B {
                        let _props = self.varint_u32()?;
                        break;
                    }
                    self.pos -= 1;
                    let key = self.read_value()?;
                    let key = match key {
                        Ok(Json::String(s)) => s,
                        Ok(other) => return Some(Err(format!("object key not a string: {other}"))),
                        Err(e) => return Some(Err(e)),
                    };
                    let value = self.read_value()?;
                    match value {
                        Ok(v) => {
                            map.insert(key, v);
                        }
                        Err(e) => return Some(Err(format!("property '{key}': {e}"))),
                    }
                }
                Json::Object(map)
            }
            0x41 => {
                // Dense JS array: length elements, then optional properties.
                let len = self.varint_u32()? as usize;
                let mut arr = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    match self.read_value()? {
                        Ok(v) => arr.push(v),
                        Err(e) => return Some(Err(format!("array element: {e}"))),
                    }
                }
                loop {
                    let inner = self.tag()?;
                    if inner == 0x24 {
                        // kEndDenseJSArray writes two varints: properties_written, length.
                        let _props = self.varint_u32()?;
                        let _len = self.varint_u32()?;
                        break;
                    }
                    self.pos -= 1;
                    // Named property on the array — decode & ignore key, but keep value.
                    if self.read_value()?.is_err() {
                        return Some(Err("array property key".into()));
                    }
                    match self.read_value()? {
                        Ok(_) => {}
                        Err(e) => return Some(Err(format!("array property: {e}"))),
                    }
                }
                Json::Array(arr)
            }
            0x61 => {
                // Sparse JS array: key/value pairs until '@', count, length.
                let mut arr: Vec<Json> = Vec::new();
                loop {
                    let inner = self.tag()?;
                    if inner == 0x40 {
                        let _props = self.varint_u32()?;
                        let _len = self.varint_u32()?;
                        break;
                    }
                    self.pos -= 1;
                    let key = self.read_value()?;
                    let idx = match key {
                        Ok(Json::Number(n)) => n.as_u64().unwrap_or(0) as usize,
                        _ => return Some(Err("sparse array non-numeric index".into())),
                    };
                    let value = self.read_value()?;
                    match value {
                        Ok(v) => {
                            if arr.len() <= idx {
                                arr.resize(idx + 1, Json::Null);
                            }
                            arr[idx] = v;
                        }
                        Err(e) => return Some(Err(format!("sparse array element: {e}"))),
                    }
                }
                Json::Array(arr)
            }
            other => {
                let start = self.pos.saturating_sub(8);
                let context: Vec<String> = self.buf[start..self.pos.min(self.buf.len())]
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                return Some(Err(format!(
                    "unsupported SerializedScriptValue tag 0x{other:02X} at byte {} (preceding bytes: {})",
                    self.pos,
                    context.join(" ")
                )));
            }
        };
        Some(Ok(value))
    }
}

/// Decodes one IndexedDB record value: `<varint record version>` + Blink SSV.
pub fn decode_idb_value(bytes: &[u8]) -> Result<Json> {
    let mut pos = 0usize;
    if decode_varint(bytes, &mut pos).is_none() {
        anyhow::bail!("missing record version varint");
    }
    let mut r = SsvReader { buf: bytes, pos };
    // Blink SSV header: kVersionTag (0xFF) + wire version (20 or 21).
    if r.tag() != Some(0xFF) {
        anyhow::bail!("missing SSV version tag");
    }
    let wire_version = r.varint_u32().unwrap_or(0);
    if wire_version >= 21 {
        // kTrailerOffsetTag (0xFE) + uint64 offset + uint32 length (zeros).
        if r.tag() != Some(0xFE) {
            anyhow::bail!("missing trailer offset tag for wire version {wire_version}");
        }
        r.pos += 12;
    }
    // V8 ValueSerializer header: kVersionTag + v8 format version.
    if r.tag() != Some(0xFF) {
        anyhow::bail!("missing V8 version tag");
    }
    if r.varint_u32().is_none() {
        anyhow::bail!("missing V8 version varint");
    }
    match r.read_value() {
        Some(Ok(v)) => Ok(v),
        Some(Err(e)) => anyhow::bail!("{e}"),
        None => anyhow::bail!("truncated SerializedScriptValue"),
    }
}

/// Decodes one encoded IDB user key starting at `pos`.
pub fn decode_idb_user_key(key: &[u8], pos: &mut usize) -> Result<Json> {
    decode_idb_key(key, pos).with_context(|| format!("decoding IDB user key at byte {pos:?}"))
}

/// Reads all IndexedDB databases under `IndexedDB/` and decodes the records
/// of every object store found in databases whose metadata is intact.
pub fn read_indexeddb(root: &Path) -> Result<IndexedDbScan> {
    let mut out = IndexedDbScan::default();
    if !root.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(root).with_context(|| format!("reading {}", root.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".indexeddb.leveldb") {
            continue;
        }
        scan_idb_database(&entry.path(), &name, &mut out)?;
    }
    Ok(out)
}

fn scan_idb_database(dir: &Path, dir_name: &str, out: &mut IndexedDbScan) -> Result<()> {
    let scan = leveldb::scan_directory(dir)?;
    out.files_read += scan.files_read;
    out.warnings.extend(scan.warnings);

    // Pass 1: resolve database name -> database id, and store id -> name.
    let mut db_names: BTreeMap<i64, String> = BTreeMap::new();
    let mut store_names: BTreeMap<(i64, i64), String> = BTreeMap::new();
    for entry in &scan.entries {
        // Global metadata prefix is 4 zero bytes (KeyPrefix(0,0,0)).
        if entry.key.starts_with(&[0u8, 0, 0, 0]) {
            match entry.key.get(4) {
                Some(&K_DATABASE_NAME_TYPE) => {
                    let mut pos = 5usize;
                    let origin = decode_bestr17_string(&entry.key, &mut pos);
                    let db = decode_bestr17_string(&entry.key, &mut pos);
                    if let (Some(origin), Some(db)) = (origin, db) {
                        let mut vpos = 0usize;
                        if let Some(id) = decode_varint(&entry.value, &mut vpos) {
                            db_names.insert(id, format!("{origin}/{db}"));
                        }
                    } else {
                        out.metadata_records += 1;
                    }
                }
                Some(&K_SCHEMA_VERSION_TYPE | &K_MAX_DATABASE_ID_TYPE | &K_DATA_VERSION_TYPE) => {
                    out.metadata_records += 1;
                }
                _ => {
                    out.internal_scope_records += 1;
                }
            }
            continue;
        }
        let Some((prefix, consumed)) = decode_key_prefix(&entry.key) else {
            out.internal_scope_records += 1;
            continue;
        };
        let rest = &entry.key[consumed..];
        // Database-level rows: prefix(db, 0, 0) + record-type byte.
        if prefix.object_store_id == 0 && prefix.index_id == 0 {
            match rest.first() {
                Some(&K_OBJECT_STORE_META_TYPE) => {
                    // 50 + varint(osid) + meta type; NAME values are raw
                    // UTF-16BE without a length prefix.
                    let mut pos = 1usize;
                    let osid = decode_varint(rest, &mut pos).unwrap_or(-1);
                    let meta_type = rest.get(pos).copied().unwrap_or(255);
                    if meta_type == 0 {
                        let name = decode_utf16be(&entry.value);
                        if !name.is_empty() {
                            store_names.insert((prefix.database_id, osid), name);
                        } else {
                            out.warnings.push(format!(
                                "{dir_name}: object store {osid} name not decodable"
                            ));
                        }
                    } else {
                        out.metadata_records += 1;
                    }
                }
                Some(
                    &K_OBJECT_STORE_FREE_LIST_TYPE
                    | &K_INDEX_FREE_LIST_TYPE
                    | &K_INDEX_META_TYPE
                    | &K_OBJECT_STORE_NAMES_TYPE,
                ) => out.metadata_records += 1,
                // DatabaseMetaData (0..=5) and anything else database-scoped.
                _ => out.metadata_records += 1,
            }
            continue;
        }
        out.metadata_records += 1;
    }

    // Pass 2: decode object-store data records.
    for entry in &scan.entries {
        if entry.key.starts_with(&[0u8, 0, 0, 0]) {
            continue;
        }
        let Some((prefix, consumed)) = decode_key_prefix(&entry.key) else {
            continue;
        };
        if prefix.index_id != K_OBJECT_STORE_DATA_INDEX_ID {
            if matches!(
                prefix.index_id,
                K_EXISTS_ENTRY_INDEX_ID | K_BLOB_ENTRY_INDEX_ID
            ) {
                out.internal_scope_records += 1;
            }
            continue;
        }
        let Some(store) = store_names.get(&(prefix.database_id, prefix.object_store_id)) else {
            out.unsupported_records.push(format!(
                "{dir_name}: data record for unknown store (db {}, store {})",
                prefix.database_id, prefix.object_store_id
            ));
            continue;
        };
        let db = db_names
            .get(&prefix.database_id)
            .cloned()
            .unwrap_or_else(|| format!("<db {}>", prefix.database_id));
        let mut pos = consumed;
        let key = match decode_idb_user_key(&entry.key, &mut pos) {
            Ok(k) => k,
            Err(e) => {
                out.unsupported_records
                    .push(format!("{dir_name}/{db}/{store}: {e:#}"));
                continue;
            }
        };
        match decode_idb_value(&entry.value) {
            Ok(value) => out.records.push(IdbRecord {
                database: db,
                store: store.clone(),
                key,
                value,
            }),
            Err(e) => out
                .unsupported_records
                .push(format!("{dir_name}/{db}/{store} (key {key}): {e:#}")),
        }
    }
    Ok(())
}

/// Decodes an `EncodeStringWithLength` UTF-16BE string (varint length + BE units).
fn decode_bestr17_string(buf: &[u8], pos: &mut usize) -> Option<String> {
    let len = decode_varint(buf, pos)? as usize;
    let end = (*pos).checked_add(len.checked_mul(2)?)?;
    if end > buf.len() {
        return None;
    }
    let s = decode_utf16be(&buf[*pos..end]);
    *pos = end;
    Some(s)
}
