use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use subsetter::{subset, GlyphRemapper};
use ttf_parser::Face;

use crate::error::Ofd2PdfError;

pub const CORE_CHECK_FONTS: &[&str] = &[
    "FZXBSK--GBK1-0",
    "FZXBSJW--GB1-0",
    "FZSSK--GBK1-0",
    "FangSong_GB2312",
    "KaiTi_GB2312",
    "SimHei",
    "SimSun",
    "MicrosoftYaHei",
];

const BENIGN_UNEMBEDDED_LATIN: &[&str] = &[
    "TimesNewRomanPSMT",
    "TimesNewRomanPS-BoldMT",
    "ArialMT",
    "Helvetica",
    "Courier",
];

const FONT_CANDIDATES: &[(&str, &[&str])] = &[
    // 方正小标宋
    (
        "FZXBSK--GBK1-0",
        &["方正小标宋_GBK.TTF", "方正小标宋简体.ttf", "FZXBSK.TTF"],
    ),
    (
        "FZXBSJW--GB1-0",
        &["方正小标宋简体.ttf", "方正小标宋_GBK.TTF", "FZXBSJW.TTF"],
    ),
    ("FZXBS", &["方正小标宋_GBK.TTF", "方正小标宋简体.ttf"]),
    // 方正大标宋
    (
        "FZDBSK--GBK1-0",
        &["方正大标宋_GBK.ttf", "方正大标宋简体.ttf"],
    ),
    ("FZDBSJW--GB1-0", &["方正大标宋_GBK.ttf"]),
    // 方正书宋 / 宋体
    ("FZSSK--GBK1-0", &["方正书宋_GBK.TTF", "宋体_常规.ttc"]),
    ("FZSSJW--GB1-0", &["方正书宋_GBK.TTF", "宋体_常规.ttc"]),
    ("SimSun", &["宋体_常规.ttc", "SimSun.ttf", "Songti.ttc"]),
    ("NSimSun", &["宋体_常规.ttc", "SimSun.ttf", "Songti.ttc"]),
    (
        "STSong",
        &["宋体_常规.ttc", "Songti.ttc", "方正书宋_GBK.TTF"],
    ),
    // 方正仿宋 / 仿宋
    (
        "FangSong_GB2312",
        &[
            "仿宋_常规.ttf",
            "MacFSGB2312.ttf",
            "方正仿宋_GBK.TTF",
            "方正仿宋简体.ttf",
        ],
    ),
    (
        "FangSong",
        &["仿宋_常规.ttf", "MacFSGB2312.ttf", "方正仿宋_GBK.TTF"],
    ),
    (
        "FZFSK--GBK1-0",
        &["方正仿宋_GBK.TTF", "仿宋_常规.ttf", "MacFSGB2312.ttf"],
    ),
    (
        "FZFSJW--GB1-0",
        &["方正仿宋简体.ttf", "方正仿宋_GBK.TTF", "仿宋_常规.ttf"],
    ),
    (
        "STFangsong",
        &["仿宋_常规.ttf", "STFangsong.ttf", "MacFSGB2312.ttf"],
    ),
    // 方正楷体 / 楷体
    (
        "KaiTi_GB2312",
        &[
            "Kaiti_GB2312.ttf",
            "楷体_常规.ttf",
            "方正楷体_GBK.TTF",
            "方正楷体简体.TTF",
        ],
    ),
    (
        "KaiTi",
        &["楷体_常规.ttf", "Kaiti_GB2312.ttf", "方正楷体_GBK.TTF"],
    ),
    (
        "FZKTK--GBK1-0",
        &["方正楷体_GBK.TTF", "楷体_常规.ttf", "Kaiti_GB2312.ttf"],
    ),
    (
        "FZKTJW--GB1-0",
        &["方正楷体简体.TTF", "方正楷体_GBK.TTF", "Kaiti_GB2312.ttf"],
    ),
    ("STKaiti", &["楷体_常规.ttf", "Kaiti_GB2312.ttf"]),
    // 方正黑体 / 黑体
    (
        "SimHei",
        &["黑体_常规.ttf", "方正黑体_GBK.TTF", "方正黑体简体.TTF"],
    ),
    ("FZHTK--GBK1-0", &["方正黑体_GBK.TTF", "黑体_常规.ttf"]),
    (
        "FZHTJW--GB1-0",
        &["方正黑体简体.TTF", "方正黑体_GBK.TTF", "黑体_常规.ttf"],
    ),
    ("STHeiti", &["黑体_常规.ttf", "STHeiti Light.ttc"]),
    // 微软雅黑
    (
        "MicrosoftYaHei",
        &["msyh.ttc", "黑体_常规.ttf", "思源黑体 CN Regular.otf"],
    ),
    (
        "MicrosoftYaHei-Bold",
        &["msyhbd.ttc", "黑体_常规.ttf", "思源黑体 CN Bold.otf"],
    ),
    ("MicrosoftYaHeiLight", &["msyhl.ttc", "msyh.ttc"]),
    // 思源系列
    (
        "SourceHanSansCN-Regular",
        &["msyh.ttc", "思源黑体 CN Regular.otf"],
    ),
    (
        "SourceHanSansCN-Bold",
        &["msyhbd.ttc", "思源黑体 CN Bold.otf"],
    ),
    (
        "SourceHanSansCN-Medium",
        &["思源黑体 CN Medium.ttf", "msyh.ttc"],
    ),
];

#[derive(Debug, Clone, Serialize)]
pub struct FontCheckReport {
    pub search_dirs: Vec<PathBuf>,
    pub indexed_count: usize,
    pub fonts: BTreeMap<String, Option<PathBuf>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EmbedFontsResult {
    pub status: String,
    pub modified: bool,
    pub embedded: Vec<String>,
    pub skipped_already_embedded: Vec<String>,
    pub unmapped: Vec<String>,
    pub unhandled: Vec<String>,
    pub unused_unembedded: Vec<String>,
    pub missing_glyphs: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfFontRow {
    pub name: String,
    #[serde(rename = "type")]
    pub font_type: String,
    pub encoding: String,
    pub emb: bool,
    pub sub: bool,
    pub uni: bool,
    pub object_id: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontGateReport {
    pub gate_passed: bool,
    pub total_fonts: usize,
    pub embedded_count: usize,
    pub unembedded_critical: Vec<String>,
    pub unembedded_benign: Vec<String>,
    pub unembedded_unused: Vec<String>,
    pub missing_glyphs: BTreeMap<String, Vec<String>>,
    pub unhandled: Vec<String>,
    pub reasons: Vec<String>,
}

pub fn strip_subset_prefix(basefont: &str) -> String {
    let trimmed = basefont.trim_start_matches('/');
    let bytes = trimmed.as_bytes();
    if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(|b| b.is_ascii_uppercase()) {
        trimmed[7..].to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn has_subset_prefix(basefont: &str) -> bool {
    let trimmed = basefont.trim_start_matches('/');
    let bytes = trimmed.as_bytes();
    bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(|b| b.is_ascii_uppercase())
}

fn expand_home(path_str: &str) -> PathBuf {
    if let Some(rest) = path_str.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path_str)
}

pub fn default_font_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push(expand_home("~/Library/Fonts"));
        dirs.push(expand_home(
            "~/Library/Containers/com.kingsoft.wpsoffice.mac/Data/Library/Fonts",
        ));
        dirs.push(PathBuf::from("/Library/Fonts"));
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/System/Library/Fonts/Supplemental"));
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local_app).join("Microsoft/Windows/Fonts"));
        }
        if let Some(win_dir) = std::env::var_os("WINDIR") {
            dirs.push(PathBuf::from(win_dir).join("Fonts"));
        } else {
            dirs.push(PathBuf::from("C:\\Windows\\Fonts"));
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        dirs.push(expand_home("~/.local/share/fonts"));
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
    }
    dirs
}

pub fn get_effective_search_dirs(extra_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for d in extra_dirs {
        if !d.as_os_str().is_empty() {
            dirs.push(expand_home(&d.to_string_lossy()));
        }
    }
    if let Ok(env_dirs) = std::env::var("OFD2PDF_FONT_DIRS") {
        for part in std::env::split_paths(&env_dirs) {
            if !part.as_os_str().is_empty() {
                dirs.push(expand_home(&part.to_string_lossy()));
            }
        }
    }
    dirs.extend(default_font_search_dirs());
    dirs
}

pub fn build_font_index(search_dirs: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let mut index = BTreeMap::new();
    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        let mut names = Vec::new();
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc") {
                names.push((lower, entry.path()));
            }
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        for (lower, full) in names {
            index.entry(lower).or_insert(full);
        }
    }
    index
}

pub fn is_cff_opentype(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && &magic == b"OTTO"
}

fn normalize_font_stem(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn resolve_font_path(
    basefont: &str,
    font_index: &BTreeMap<String, PathBuf>,
    allow_cff: bool,
) -> Option<PathBuf> {
    let clean = strip_subset_prefix(basefont);
    let primary_key = clean.split(',').next().unwrap_or(&clean).trim();

    for key in [clean.as_str(), primary_key] {
        if let Some((_, cands)) = FONT_CANDIDATES.iter().find(|(k, _)| *k == key) {
            for cand in *cands {
                if let Some(hit) = font_index.get(&cand.to_lowercase()) {
                    if !allow_cff && is_cff_opentype(hit) {
                        continue;
                    }
                    return Some(hit.clone());
                }
            }
        }
    }

    let norm_target = normalize_font_stem(&clean);
    for (fn_lower, full_path) in font_index {
        let stem = Path::new(fn_lower)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(fn_lower);
        if normalize_font_stem(stem) == norm_target {
            if !allow_cff && is_cff_opentype(full_path) {
                continue;
            }
            return Some(full_path.clone());
        }
    }

    None
}

pub fn check_fonts(extra_dirs: &[PathBuf]) -> FontCheckReport {
    let search_dirs = get_effective_search_dirs(extra_dirs);
    let index = build_font_index(&search_dirs);
    let mut fonts = BTreeMap::new();
    for &name in CORE_CHECK_FONTS {
        fonts.insert(name.to_string(), resolve_font_path(name, &index, true));
    }
    FontCheckReport {
        search_dirs,
        indexed_count: index.len(),
        fonts,
    }
}

fn is_pdf_whitespace(b: u8) -> bool {
    matches!(b, 0x00 | b'\t' | b'\n' | 0x0C | b'\r' | b' ')
}

fn is_pdf_delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn decode_pdf_literal_inner(inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    let n = inner.len();
    while i < n {
        let c = inner[i];
        if c == b'\\' {
            i += 1;
            if i >= n {
                break;
            }
            let d = inner[i];
            match d {
                b'\r' => {
                    if i + 1 < n && inner[i + 1] == b'\n' {
                        i += 1;
                    }
                }
                b'\n' => {}
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0C),
                b'0'..=b'7' => {
                    let mut j = i;
                    let mut val: u16 = 0;
                    while j < n && j < i + 3 && (b'0'..=b'7').contains(&inner[j]) {
                        val = val * 8 + u16::from(inner[j] - b'0');
                        j += 1;
                    }
                    out.push((val & 0xFF) as u8);
                    i = j - 1;
                }
                other => out.push(other),
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

fn read_literal_string(raw: &[u8], start: usize) -> (Vec<u8>, usize) {
    let n = raw.len();
    let mut i = start + 1;
    let buf_start = i;
    let mut depth = 1usize;
    while i < n {
        let c = raw[i];
        if c == b'\\' {
            i += 2;
            continue;
        }
        if c == b'(' {
            depth += 1;
        } else if c == b')' {
            depth -= 1;
            if depth == 0 {
                return (decode_pdf_literal_inner(&raw[buf_start..i]), i + 1);
            }
        }
        i += 1;
    }
    (decode_pdf_literal_inner(&raw[buf_start..n]), n)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn read_hex_string(raw: &[u8], start: usize) -> (Vec<u8>, usize) {
    let n = raw.len();
    let mut end = start + 1;
    while end < n && raw[end] != b'>' {
        end += 1;
    }
    let next_pos = if end < n { end + 1 } else { n };
    let mut nibbles = Vec::new();
    for &b in &raw[start + 1..end] {
        if is_pdf_whitespace(b) {
            continue;
        }
        let Some(v) = hex_val(b) else {
            return (Vec::new(), next_pos);
        };
        nibbles.push(v);
    }
    if nibbles.len() % 2 == 1 {
        nibbles.push(0);
    }
    let bytes = nibbles
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| (c[0] << 4) | c[1])
        .collect();
    (bytes, next_pos)
}

fn skip_pdf_dict(raw: &[u8], start: usize) -> usize {
    let n = raw.len();
    let mut i = start + 2;
    let mut depth = 1usize;
    while i < n && depth > 0 {
        match raw[i] {
            b'%' => {
                while i < n && raw[i] != b'\n' && raw[i] != b'\r' {
                    i += 1;
                }
            }
            b'(' => {
                let (_, next_i) = read_literal_string(raw, i);
                i = next_i;
            }
            b'<' => {
                if i + 1 < n && raw[i + 1] == b'<' {
                    depth += 1;
                    i += 2;
                } else {
                    let (_, next_i) = read_hex_string(raw, i);
                    i = next_i;
                }
            }
            b'>' if i + 1 < n && raw[i + 1] == b'>' => {
                depth -= 1;
                i += 2;
            }
            _ => i += 1,
        }
    }
    i
}

pub fn iter_pdf_content_text_runs(raw_bytes: &[u8]) -> Vec<(String, Vec<Vec<u8>>)> {
    let n = raw_bytes.len();
    let mut i = 0;
    let mut current_font: Option<String> = None;
    let mut last_name: Option<String> = None;
    let mut pending_strings: Vec<Vec<u8>> = Vec::new();
    let mut array_depth = 0usize;
    let mut runs = Vec::new();

    while i < n {
        let b = raw_bytes[i];
        if is_pdf_whitespace(b) {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < n && raw_bytes[i] != b'\n' && raw_bytes[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'(' {
            let (val, next_i) = read_literal_string(raw_bytes, i);
            pending_strings.push(val);
            i = next_i;
            continue;
        }
        if b == b'<' {
            if i + 1 < n && raw_bytes[i + 1] == b'<' {
                i = skip_pdf_dict(raw_bytes, i);
                pending_strings.clear();
                last_name = None;
            } else {
                let (val, next_i) = read_hex_string(raw_bytes, i);
                pending_strings.push(val);
                i = next_i;
            }
            continue;
        }
        if b == b'[' {
            array_depth += 1;
            if array_depth == 1 {
                pending_strings.clear();
            }
            i += 1;
            continue;
        }
        if b == b']' {
            array_depth = array_depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if b == b'/' {
            let mut j = i + 1;
            while j < n && !is_pdf_whitespace(raw_bytes[j]) && !is_pdf_delimiter(raw_bytes[j]) {
                j += 1;
            }
            let name = String::from_utf8_lossy(&raw_bytes[i + 1..j]).into_owned();
            last_name = Some(format!("/{name}"));
            i = j;
            continue;
        }
        if is_pdf_delimiter(b) {
            i += 1;
            continue;
        }

        let mut j = i + 1;
        while j < n && !is_pdf_whitespace(raw_bytes[j]) && !is_pdf_delimiter(raw_bytes[j]) {
            j += 1;
        }
        let word = &raw_bytes[i..j];
        i = j;

        if word[0].is_ascii_digit() || matches!(word[0], b'+' | b'-' | b'.') {
            if let Ok(s) = std::str::from_utf8(word) {
                if s.parse::<f64>().is_ok() {
                    continue;
                }
            }
        }

        if word == b"Tf" {
            if let Some(fname) = last_name.take() {
                current_font = Some(fname);
            }
            pending_strings.clear();
        } else if matches!(word, b"Tj" | b"TJ" | b"'" | b"\"") {
            if let Some(ref fname) = current_font {
                if !pending_strings.is_empty() {
                    runs.push((fname.clone(), std::mem::take(&mut pending_strings)));
                }
            }
            pending_strings.clear();
            last_name = None;
        } else {
            pending_strings.clear();
            last_name = None;
        }
    }

    runs
}

fn decode_utf16be_codepoints(bytes: &[u8], out: &mut BTreeSet<u32>) {
    let mut i = 0;
    let n = bytes.len();
    while i + 1 < n {
        let w1 = (u32::from(bytes[i]) << 8) | u32::from(bytes[i + 1]);
        if (0xD800..=0xDBFF).contains(&w1) && i + 3 < n {
            let w2 = (u32::from(bytes[i + 2]) << 8) | u32::from(bytes[i + 3]);
            if (0xDC00..=0xDFFF).contains(&w2) {
                let cp = 0x10000 + ((w1 - 0xD800) << 10) + (w2 - 0xDC00);
                out.insert(cp);
                i += 4;
                continue;
            }
        }
        if w1 != 0 {
            out.insert(w1);
        }
        i += 2;
    }
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        Object::Reference(id) => match doc.get_object(*id).ok()? {
            Object::Dictionary(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        },
        _ => None,
    }
}

fn resolve_object<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn dict_name_str(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<String> {
    let obj = dict.get(key).ok()?;
    let resolved = resolve_object(doc, obj)?;
    match resolved {
        Object::Name(n) => Some(format!("/{}", String::from_utf8_lossy(n))),
        _ => None,
    }
}

fn decompress_stream_bytes(stream: &Stream) -> Vec<u8> {
    stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone())
}

fn iter_container_content_streams(doc: &Document, container: &Object) -> Vec<Vec<u8>> {
    let mut streams = Vec::new();
    let Some(dict) = resolve_dict(doc, container) else {
        return streams;
    };
    if let Ok(contents) = dict.get(b"Contents") {
        if let Some(resolved) = resolve_object(doc, contents) {
            match resolved {
                Object::Array(arr) => {
                    for item in arr {
                        if let Some(Object::Stream(st)) = resolve_object(doc, item) {
                            streams.push(decompress_stream_bytes(st));
                        }
                    }
                }
                Object::Stream(st) => {
                    streams.push(decompress_stream_bytes(st));
                }
                _ => {}
            }
        }
    } else if let Some(Object::Stream(st)) = resolve_object(doc, container) {
        streams.push(decompress_stream_bytes(st));
    }
    streams
}

fn collect_used_cids_from_container(
    doc: &Document,
    container: &Object,
    used_by_base: &mut HashMap<String, BTreeSet<u32>>,
    visited_xobjects: &mut HashSet<ObjectId>,
) {
    let Some(container_dict) = resolve_dict(doc, container) else {
        return;
    };
    let Some(res_obj) = container_dict.get(b"Resources").ok() else {
        return;
    };
    let Some(res_dict) = resolve_dict(doc, res_obj) else {
        return;
    };

    let mut font_map: HashMap<String, String> = HashMap::new();
    if let Ok(fonts_obj) = res_dict.get(b"Font") {
        if let Some(fonts_dict) = resolve_dict(doc, fonts_obj) {
            for (k, v) in fonts_dict.iter() {
                let Some(fo) = resolve_dict(doc, v) else {
                    continue;
                };
                if dict_name_str(doc, fo, b"Subtype").as_deref() == Some("/Type0") {
                    let enc = dict_name_str(doc, fo, b"Encoding").unwrap_or_default();
                    if enc == "/UniGB-UCS2-H" || enc == "/UniGB-UTF16-H" {
                        if let Some(base_raw) = dict_name_str(doc, fo, b"BaseFont") {
                            let res_key = format!("/{}", String::from_utf8_lossy(k));
                            font_map.insert(res_key, strip_subset_prefix(&base_raw));
                        }
                    }
                }
            }
        }
    }

    if !font_map.is_empty() {
        for raw_bytes in iter_container_content_streams(doc, container) {
            for (fname, chunks) in iter_pdf_content_text_runs(&raw_bytes) {
                if let Some(base) = font_map.get(&fname) {
                    let set = used_by_base.entry(base.clone()).or_default();
                    for chunk in chunks {
                        decode_utf16be_codepoints(&chunk, set);
                    }
                }
            }
        }
    }

    if let Ok(xobjs) = res_dict.get(b"XObject") {
        if let Some(xobj_dict) = resolve_dict(doc, xobjs) {
            for (_, xv) in xobj_dict.iter() {
                if let Object::Reference(xid) = xv {
                    if !visited_xobjects.insert(*xid) {
                        continue;
                    }
                }
                if let Some(xdict) = resolve_dict(doc, xv) {
                    if dict_name_str(doc, xdict, b"Subtype").as_deref() == Some("/Form") {
                        collect_used_cids_from_container(doc, xv, used_by_base, visited_xobjects);
                    }
                }
            }
        }
    }
}

fn font_descriptor_has_stream(doc: &Document, fd_obj: &Object) -> bool {
    let Some(fd_dict) = resolve_dict(doc, fd_obj) else {
        return false;
    };
    fd_dict.has(b"FontFile") || fd_dict.has(b"FontFile2") || fd_dict.has(b"FontFile3")
}

fn font_is_embedded(doc: &Document, font_dict: &Dictionary) -> bool {
    let subtype = dict_name_str(doc, font_dict, b"Subtype").unwrap_or_default();
    if subtype == "/Type0" {
        let Ok(desc_obj) = font_dict.get(b"DescendantFonts") else {
            return false;
        };
        let Some(Object::Array(desc_arr)) = resolve_object(doc, desc_obj) else {
            return false;
        };
        let Some(first) = desc_arr.first() else {
            return false;
        };
        let Some(df_dict) = resolve_dict(doc, first) else {
            return false;
        };
        let Ok(fd_obj) = df_dict.get(b"FontDescriptor") else {
            return false;
        };
        return font_descriptor_has_stream(doc, fd_obj);
    }
    let Ok(fd_obj) = font_dict.get(b"FontDescriptor") else {
        return false;
    };
    font_descriptor_has_stream(doc, fd_obj)
}

fn make_flate_stream(raw_bytes: &[u8], length1: Option<usize>) -> Result<Stream, Ofd2PdfError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw_bytes)?;
    let compressed = encoder.finish()?;
    let mut dict = Dictionary::new();
    dict.set(b"Filter", Object::Name(b"FlateDecode".to_vec()));
    dict.set(b"Length", Object::Integer(compressed.len() as i64));
    if let Some(len1) = length1 {
        dict.set(b"Length1", Object::Integer(len1 as i64));
    }
    Ok(Stream::new(dict, compressed))
}

fn build_tounicode_cmap(cids: &[u32]) -> Vec<u8> {
    let mut lines = vec![
        "/CIDInit /ProcSet findresource begin".to_string(),
        "12 dict begin".to_string(),
        "begincmap".to_string(),
        "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def".to_string(),
        "/CMapName /Adobe-Identity-UCS def".to_string(),
        "/CMapType 2 def".to_string(),
        "1 begincodespacerange".to_string(),
        "<0000> <FFFF>".to_string(),
        "endcodespacerange".to_string(),
    ];

    for chunk in cids.chunks(100) {
        lines.push(format!("{} beginbfchar", chunk.len()));
        for &c in chunk {
            lines.push(format!("<{c:04X}> <{c:04X}>"));
        }
        lines.push("endbfchar".to_string());
    }
    lines.extend([
        "endcmap".to_string(),
        "CMapName currentdict /CMap defineresource pop".to_string(),
        "end".to_string(),
        "end".to_string(),
    ]);
    lines.join("\n").into_bytes()
}

struct Type0Subset {
    raw_ttf: Vec<u8>,
    gid_map: BTreeMap<u32, u16>,
    missing: Vec<u32>,
}

fn subset_type0_font(font_path: &Path, cids: &BTreeSet<u32>) -> Result<Type0Subset, Ofd2PdfError> {
    let font_data = fs::read(font_path)?;
    let face = Face::parse(&font_data, 0).map_err(|e| {
        Ofd2PdfError::FontEmbedFailed(format!("Failed to parse font {}: {e}", font_path.display()))
    })?;

    let mut remapper = GlyphRemapper::new();
    let mut old_gids: BTreeMap<u32, u16> = BTreeMap::new();
    let mut missing = Vec::new();

    for &cid in cids {
        let matched = char::from_u32(cid).and_then(|ch| face.glyph_index(ch));
        match matched {
            Some(gid) => {
                remapper.remap(gid.0);
                old_gids.insert(cid, gid.0);
            }
            None => missing.push(cid),
        }
    }

    if old_gids.is_empty() {
        return Ok(Type0Subset {
            raw_ttf: Vec::new(),
            gid_map: BTreeMap::new(),
            missing,
        });
    }

    let sub_bytes = subset(&font_data, 0, &remapper).map_err(|e| {
        Ofd2PdfError::FontEmbedFailed(format!(
            "Font subsetting failed for {}: {e:?}",
            font_path.display()
        ))
    })?;

    let mut gid_map = BTreeMap::new();
    for (cid, old_gid) in old_gids {
        if let Some(new_gid) = remapper.get(old_gid) {
            gid_map.insert(cid, new_gid);
        }
    }

    Ok(Type0Subset {
        raw_ttf: sub_bytes,
        gid_map,
        missing,
    })
}

fn calc_sfnt_checksum(data: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    for chunk in data.chunks(4) {
        let mut buf = [0u8; 4];
        buf[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(buf));
    }
    sum
}

fn build_cmap_format4_table(code_to_gid: &BTreeMap<u16, u16>) -> Vec<u8> {
    // 将连续且 GID 同步递增的码点归并为 segment，确保每段均可使用 idRangeOffset=0
    let mut segments: Vec<(u16, u16, i16)> = Vec::new();
    for (&code, &gid) in code_to_gid {
        if code == 0xFFFF {
            continue;
        }
        let delta = (i32::from(gid) - i32::from(code)) as i16;
        if let Some(last) = segments.last_mut() {
            if last.1.checked_add(1) == Some(code) && last.2 == delta {
                last.1 = code;
                continue;
            }
        }
        segments.push((code, code, delta));
    }
    segments.push((0xFFFF, 0xFFFF, 1));

    let seg_count = segments.len() as u16;
    let seg_count_x2 = seg_count * 2;
    let max_pow2 = 1u16 << (15 - seg_count.leading_zeros());
    let search_range = 2 * max_pow2;
    let entry_selector = max_pow2.trailing_zeros() as u16;
    let range_shift = seg_count_x2 - search_range;

    let subtable_len = 16 + (segments.len() * 8);
    let mut subtable = Vec::with_capacity(subtable_len);
    subtable.extend_from_slice(&4u16.to_be_bytes()); // format
    subtable.extend_from_slice(&(subtable_len as u16).to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes()); // language
    subtable.extend_from_slice(&seg_count_x2.to_be_bytes());
    subtable.extend_from_slice(&search_range.to_be_bytes());
    subtable.extend_from_slice(&entry_selector.to_be_bytes());
    subtable.extend_from_slice(&range_shift.to_be_bytes());

    for &(_, end, _) in &segments {
        subtable.extend_from_slice(&end.to_be_bytes());
    }
    subtable.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
    for &(start, _, _) in &segments {
        subtable.extend_from_slice(&start.to_be_bytes());
    }
    for &(_, _, delta) in &segments {
        subtable.extend_from_slice(&delta.to_be_bytes());
    }
    for _ in &segments {
        subtable.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset = 0
    }

    let mut cmap = Vec::with_capacity(12 + subtable.len());
    cmap.extend_from_slice(&0u16.to_be_bytes()); // version
    cmap.extend_from_slice(&1u16.to_be_bytes()); // numTables
    cmap.extend_from_slice(&3u16.to_be_bytes()); // platformID = Windows
    cmap.extend_from_slice(&1u16.to_be_bytes()); // encodingID = Unicode BMP
    cmap.extend_from_slice(&12u32.to_be_bytes()); // offset
    cmap.extend_from_slice(&subtable);
    cmap
}

/// 向 subsetter 输出的 sfnt 字体注入标准 Windows Unicode (3,1) cmap 表，确保 /TrueType 简单字体可查字形。
fn inject_windows_unicode_cmap(
    sfnt: &[u8],
    code_to_gid: &BTreeMap<u16, u16>,
) -> Result<Vec<u8>, Ofd2PdfError> {
    if sfnt.len() < 12 {
        return Err(Ofd2PdfError::FontEmbedFailed(
            "Invalid subset sfnt header".to_string(),
        ));
    }
    let sfnt_version = &sfnt[0..4];
    let num_tables = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    let records_end = 12 + num_tables * 16;
    if sfnt.len() < records_end {
        return Err(Ofd2PdfError::FontEmbedFailed(
            "Truncated sfnt table directory".to_string(),
        ));
    }

    let mut tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    for idx in 0..num_tables {
        let base = 12 + idx * 16;
        let tag: [u8; 4] = sfnt[base..base + 4].try_into().unwrap();
        let offset = u32::from_be_bytes(sfnt[base + 8..base + 12].try_into().unwrap()) as usize;
        let length = u32::from_be_bytes(sfnt[base + 12..base + 16].try_into().unwrap()) as usize;
        if offset + length > sfnt.len() {
            return Err(Ofd2PdfError::FontEmbedFailed(
                "Invalid sfnt table slice".to_string(),
            ));
        }
        tables.insert(tag, sfnt[offset..offset + length].to_vec());
    }

    tables.insert(*b"cmap", build_cmap_format4_table(code_to_gid));
    if let Some(head) = tables.get_mut(b"head") {
        if head.len() >= 12 {
            head[8..12].fill(0);
        }
    }

    let new_num = tables.len() as u16;
    let max_pow2 = 1u16 << (15 - new_num.leading_zeros());
    let search_range = max_pow2 * 16;
    let entry_selector = max_pow2.trailing_zeros() as u16;
    let range_shift = new_num * 16 - search_range;

    let mut out = Vec::with_capacity(sfnt.len() + 512);
    out.extend_from_slice(sfnt_version);
    out.extend_from_slice(&new_num.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let mut cur_offset = 12 + (tables.len() * 16);
    let mut head_file_offset = None;

    for (tag, data) in &tables {
        let checksum = calc_sfnt_checksum(data);
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum.to_be_bytes());
        out.extend_from_slice(&(cur_offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        if tag == b"head" {
            head_file_offset = Some(cur_offset);
        }
        let padded = (data.len() + 3) & !3;
        cur_offset += padded;
    }

    for data in tables.values() {
        out.extend_from_slice(data);
        let pad = ((data.len() + 3) & !3) - data.len();
        out.resize(out.len() + pad, 0);
    }

    if let Some(hoff) = head_file_offset {
        if hoff + 12 <= out.len() {
            let total_sum = calc_sfnt_checksum(&out);
            let adj = 0xB1B0_AFBAu32.wrapping_sub(total_sum);
            out[hoff + 8..hoff + 12].copy_from_slice(&adj.to_be_bytes());
        }
    }

    Ok(out)
}

fn subset_truetype_latin(font_path: &Path) -> Result<Vec<u8>, Ofd2PdfError> {
    let font_data = fs::read(font_path)?;
    let face = Face::parse(&font_data, 0).map_err(|e| {
        Ofd2PdfError::FontEmbedFailed(format!("Failed to parse font {}: {e}", font_path.display()))
    })?;

    let mut remapper = GlyphRemapper::new();
    let mut old_gids = Vec::new();
    for cp in 0x20u16..=0xFFu16 {
        if let Some(ch) = char::from_u32(u32::from(cp)) {
            if let Some(gid) = face.glyph_index(ch) {
                remapper.remap(gid.0);
                old_gids.push((cp, gid.0));
            }
        }
    }

    let sub_bytes = subset(&font_data, 0, &remapper).map_err(|e| {
        Ofd2PdfError::FontEmbedFailed(format!(
            "Latin font subsetting failed for {}: {e:?}",
            font_path.display()
        ))
    })?;

    let mut code_to_gid = BTreeMap::new();
    for (cp, old_gid) in old_gids {
        if let Some(new_gid) = remapper.get(old_gid) {
            code_to_gid.insert(cp, new_gid);
        }
    }
    inject_windows_unicode_cmap(&sub_bytes, &code_to_gid)
}

pub fn process_pdf(
    src_path: &Path,
    dst_path: &Path,
    extra_font_dirs: &[PathBuf],
) -> Result<EmbedFontsResult, Ofd2PdfError> {
    let search_dirs = get_effective_search_dirs(extra_font_dirs);
    let font_index = build_font_index(&search_dirs);

    let mut doc = Document::load(src_path).map_err(|e| {
        Ofd2PdfError::FontEmbedFailed(format!("Failed to load PDF {}: {e}", src_path.display()))
    })?;

    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut used_type0: HashMap<String, BTreeSet<u32>> = HashMap::new();
    let mut visited_xobjects = HashSet::new();

    for pid in &page_ids {
        collect_used_cids_from_container(
            &doc,
            &Object::Reference(*pid),
            &mut used_type0,
            &mut visited_xobjects,
        );
    }

    let mut type0_cache: HashMap<String, (Vec<u8>, BTreeMap<u32, u16>)> = HashMap::new();
    let mut tt_cache: HashMap<String, Vec<u8>> = HashMap::new();
    let mut embedded_list = Vec::new();
    let mut skipped_embedded = Vec::new();
    let mut unmapped = BTreeSet::new();
    let mut unhandled = BTreeSet::new();
    let mut unused_unembedded = BTreeSet::new();
    let mut missing_glyphs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut modified = false;
    let mut processed_fonts = HashSet::new();
    let mut seen_containers = HashSet::new();

    // 收集所有待检查 Font 字典中的 Font 引用或内联对象 ID
    let mut font_targets: Vec<ObjectId> = Vec::new();
    let mut stack: Vec<ObjectId> = page_ids;
    while let Some(cid) = stack.pop() {
        if !seen_containers.insert(cid) {
            continue;
        }
        let Ok(obj) = doc.get_object(cid) else {
            continue;
        };
        let Some(dict) = resolve_dict(&doc, obj) else {
            continue;
        };
        let Ok(res_obj) = dict.get(b"Resources") else {
            continue;
        };
        let Some(res_dict) = resolve_dict(&doc, res_obj) else {
            continue;
        };
        if let Ok(fonts_obj) = res_dict.get(b"Font") {
            if let Some(fonts_dict) = resolve_dict(&doc, fonts_obj) {
                for (_, fv) in fonts_dict.iter() {
                    if let Object::Reference(fid) = fv {
                        if processed_fonts.insert(*fid) {
                            font_targets.push(*fid);
                        }
                    }
                }
            }
        }
        if let Ok(xobjs) = res_dict.get(b"XObject") {
            if let Some(xobj_dict) = resolve_dict(&doc, xobjs) {
                for (_, xv) in xobj_dict.iter() {
                    if let Object::Reference(xid) = xv {
                        if let Some(xdict) = resolve_dict(&doc, xv) {
                            if dict_name_str(&doc, xdict, b"Subtype").as_deref() == Some("/Form") {
                                stack.push(*xid);
                            }
                        }
                    }
                }
            }
        }
    }

    for fid in font_targets {
        let fid_obj = Object::Reference(fid);
        let Some(fo_dict) = resolve_dict(&doc, &fid_obj) else {
            continue;
        };
        let base_raw = dict_name_str(&doc, fo_dict, b"BaseFont").unwrap_or_default();
        let base = strip_subset_prefix(&base_raw);
        let subtype = dict_name_str(&doc, fo_dict, b"Subtype").unwrap_or_default();

        if font_is_embedded(&doc, fo_dict) {
            if !skipped_embedded.contains(&base) {
                skipped_embedded.push(base);
            }
            continue;
        }

        if subtype == "/Type0" {
            let enc = dict_name_str(&doc, fo_dict, b"Encoding").unwrap_or_default();
            if enc != "/UniGB-UCS2-H" && enc != "/UniGB-UTF16-H" {
                unhandled.insert(format!("{base} (Type0 encoding={enc})"));
                continue;
            }

            if !type0_cache.contains_key(&base) {
                let cids = used_type0.get(&base);
                let Some(cids) = cids.filter(|s| !s.is_empty()) else {
                    unused_unembedded.insert(base);
                    continue;
                };
                let non_bmp: Vec<u32> = cids.iter().copied().filter(|&c| c > 0xFFFF).collect();
                if !non_bmp.is_empty() {
                    let samples: Vec<String> = non_bmp
                        .iter()
                        .take(5)
                        .map(|c| format!("U+{c:04X}"))
                        .collect();
                    unhandled.insert(format!(
                        "{base} (non-BMP codepoints: {})",
                        samples.join(", ")
                    ));
                    continue;
                }
                let Some(fpath) = resolve_font_path(&base, &font_index, false) else {
                    if resolve_font_path(&base, &font_index, true).is_some() {
                        unhandled.insert(format!(
                            "{base} (CFF OpenType .otf unsupported for FontFile2)"
                        ));
                    } else {
                        unmapped.insert(base);
                    }
                    continue;
                };
                let sub = subset_type0_font(&fpath, cids)?;
                if !sub.missing.is_empty() {
                    let list: Vec<String> = sub
                        .missing
                        .iter()
                        .take(10)
                        .map(|x| format!("0x{x:04X}"))
                        .collect();
                    missing_glyphs.insert(base.clone(), list);
                }
                if sub.raw_ttf.is_empty() {
                    unhandled.insert(format!("{base} (empty subset)"));
                    continue;
                }
                type0_cache.insert(base.clone(), (sub.raw_ttf, sub.gid_map));
            }

            let (raw_ttf, gid_map) = &type0_cache[&base];
            let df_id = match fo_dict
                .get(b"DescendantFonts")
                .ok()
                .and_then(|o| resolve_object(&doc, o))
            {
                Some(Object::Array(arr)) => match arr.first() {
                    Some(Object::Reference(id)) => *id,
                    _ => {
                        unhandled.insert(format!("{base} (inline DescendantFonts unsupported)"));
                        continue;
                    }
                },
                _ => {
                    unhandled.insert(format!("{base} (no DescendantFonts)"));
                    continue;
                }
            };

            let df_obj = Object::Reference(df_id);
            let fd_id =
                match resolve_dict(&doc, &df_obj).and_then(|df| df.get(b"FontDescriptor").ok()) {
                    Some(Object::Reference(id)) => *id,
                    _ => {
                        unhandled.insert(format!("{base} (no FontDescriptor)"));
                        continue;
                    }
                };

            let fs_stream = make_flate_stream(raw_ttf, Some(raw_ttf.len()))?;
            let fs_id = doc.add_object(Object::Stream(fs_stream));
            if let Ok(Object::Dictionary(ref mut fd_dict)) = doc.get_object_mut(fd_id) {
                fd_dict.set(b"FontFile2", Object::Reference(fs_id));
            }

            let maxc = gid_map.keys().copied().max().unwrap_or(0) as usize;
            let mut arr = vec![0u8; 2 * (maxc + 1)];
            for (&c, &g) in gid_map {
                let idx = (c as usize) * 2;
                arr[idx] = (g >> 8) as u8;
                arr[idx + 1] = g as u8;
            }
            let cid_stream = make_flate_stream(&arr, None)?;
            let cid_id = doc.add_object(Object::Stream(cid_stream));
            if let Ok(Object::Dictionary(ref mut df_dict)) = doc.get_object_mut(df_id) {
                df_dict.set(b"CIDToGIDMap", Object::Reference(cid_id));
                df_dict.set(b"DW", Object::Integer(1000));
            }

            let tu_keys: Vec<u32> = gid_map.keys().copied().collect();
            let tu_bytes = build_tounicode_cmap(&tu_keys);
            let tu_stream = make_flate_stream(&tu_bytes, None)?;
            let tu_id = doc.add_object(Object::Stream(tu_stream));

            if let Ok(Object::Dictionary(ref mut f_dict)) = doc.get_object_mut(fid) {
                f_dict.set(b"Encoding", Object::Name(b"Identity-H".to_vec()));
                f_dict.set(b"ToUnicode", Object::Reference(tu_id));
            }

            let label = format!("{base}(Type0)");
            if !embedded_list.contains(&label) {
                embedded_list.push(label);
            }
            modified = true;
        } else if subtype == "/TrueType" {
            let Ok(Object::Reference(fd_id)) = fo_dict.get(b"FontDescriptor") else {
                continue;
            };
            let fd_id = *fd_id;
            let Some(fpath) = resolve_font_path(&base, &font_index, false) else {
                if resolve_font_path(&base, &font_index, true).is_some() {
                    unhandled.insert(format!(
                        "{base} (CFF OpenType .otf unsupported for FontFile2)"
                    ));
                } else {
                    unmapped.insert(base);
                }
                continue;
            };
            if !tt_cache.contains_key(&base) {
                tt_cache.insert(base.clone(), subset_truetype_latin(&fpath)?);
            }
            let raw_ttf = &tt_cache[&base];
            let fs_stream = make_flate_stream(raw_ttf, Some(raw_ttf.len()))?;
            let fs_id = doc.add_object(Object::Stream(fs_stream));
            if let Ok(Object::Dictionary(ref mut fd_dict)) = doc.get_object_mut(fd_id) {
                fd_dict.set(b"FontFile2", Object::Reference(fs_id));
            }

            let label = format!("{base}(TrueType)");
            if !embedded_list.contains(&label) {
                embedded_list.push(label);
            }
            modified = true;
        }
    }

    let src_abs = fs::canonicalize(src_path).unwrap_or_else(|_| src_path.to_path_buf());
    let dst_abs = if dst_path.is_absolute() {
        dst_path.to_path_buf()
    } else {
        std::env::current_dir()?.join(dst_path)
    };
    if modified || src_abs != dst_abs {
        if let Some(parent) = dst_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_dst = dst_abs.with_file_name(format!(
            "{}.tmp.{}",
            dst_abs
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("out.pdf"),
            std::process::id()
        ));
        doc.save(&tmp_dst).map_err(|e| {
            let _ = fs::remove_file(&tmp_dst);
            Ofd2PdfError::FontEmbedFailed(format!("Failed to save PDF: {e}"))
        })?;
        fs::rename(&tmp_dst, &dst_abs)?;
    }

    Ok(EmbedFontsResult {
        status: "ok".to_string(),
        modified,
        embedded: embedded_list,
        skipped_already_embedded: skipped_embedded,
        unmapped: unmapped.into_iter().collect(),
        unhandled: unhandled.into_iter().collect(),
        unused_unembedded: unused_unembedded.into_iter().collect(),
        missing_glyphs,
    })
}

fn determine_pdffont_type(doc: &Document, font_dict: &Dictionary) -> String {
    let subtype = dict_name_str(doc, font_dict, b"Subtype").unwrap_or_default();
    match subtype.as_str() {
        "/Type0" => {
            if let Ok(desc_obj) = font_dict.get(b"DescendantFonts") {
                if let Some(Object::Array(arr)) = resolve_object(doc, desc_obj) {
                    if let Some(first) = arr.first() {
                        if let Some(df) = resolve_dict(doc, first) {
                            if dict_name_str(doc, df, b"Subtype").as_deref()
                                == Some("/CIDFontType0")
                            {
                                return "CID Type 0".to_string();
                            }
                        }
                    }
                }
            }
            "CID TrueType".to_string()
        }
        "/TrueType" => "TrueType".to_string(),
        "/Type1" => "Type 1".to_string(),
        "/Type3" => "Type 3".to_string(),
        other => other.trim_start_matches('/').to_string(),
    }
}

pub fn inspect_pdf_fonts(pdf_path: &Path) -> Result<Vec<PdfFontRow>, Ofd2PdfError> {
    let doc = Document::load(pdf_path).map_err(|e| {
        Ofd2PdfError::FontEmbedFailed(format!("Failed to inspect PDF {}: {e}", pdf_path.display()))
    })?;

    let mut stack: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut seen_containers = HashSet::new();
    let mut seen_fonts = HashSet::new();
    let mut rows = Vec::new();

    while let Some(cid) = stack.pop() {
        if !seen_containers.insert(cid) {
            continue;
        }
        let Ok(obj) = doc.get_object(cid) else {
            continue;
        };
        let Some(dict) = resolve_dict(&doc, obj) else {
            continue;
        };
        let Ok(res_obj) = dict.get(b"Resources") else {
            continue;
        };
        let Some(res_dict) = resolve_dict(&doc, res_obj) else {
            continue;
        };

        if let Ok(fonts_obj) = res_dict.get(b"Font") {
            if let Some(fonts_dict) = resolve_dict(&doc, fonts_obj) {
                for (_, fv) in fonts_dict.iter() {
                    let fid = match fv {
                        Object::Reference(id) => {
                            if !seen_fonts.insert(*id) {
                                continue;
                            }
                            *id
                        }
                        _ => continue,
                    };
                    let Some(fo_dict) = resolve_dict(&doc, fv) else {
                        continue;
                    };
                    let raw_name = dict_name_str(&doc, fo_dict, b"BaseFont")
                        .unwrap_or_default()
                        .trim_start_matches('/')
                        .to_string();
                    let enc = dict_name_str(&doc, fo_dict, b"Encoding")
                        .unwrap_or_else(|| "/Custom".to_string())
                        .trim_start_matches('/')
                        .to_string();
                    let enc_norm = match enc.as_str() {
                        "WinAnsiEncoding" => "WinAnsi".to_string(),
                        "MacRomanEncoding" => "MacRoman".to_string(),
                        _ => enc,
                    };
                    rows.push(PdfFontRow {
                        name: raw_name.clone(),
                        font_type: determine_pdffont_type(&doc, fo_dict),
                        encoding: enc_norm,
                        emb: font_is_embedded(&doc, fo_dict),
                        sub: has_subset_prefix(&raw_name),
                        uni: fo_dict.has(b"ToUnicode"),
                        object_id: fid.0,
                    });
                }
            }
        }

        if let Ok(xobjs) = res_dict.get(b"XObject") {
            if let Some(xobj_dict) = resolve_dict(&doc, xobjs) {
                for (_, xv) in xobj_dict.iter() {
                    if let Object::Reference(xid) = xv {
                        if let Some(xdict) = resolve_dict(&doc, xv) {
                            if dict_name_str(&doc, xdict, b"Subtype").as_deref() == Some("/Form") {
                                stack.push(*xid);
                            }
                        }
                    }
                }
            }
        }
    }

    rows.sort_by_key(|r| r.object_id);
    Ok(rows)
}

pub fn evaluate_font_gate(
    rows: &[PdfFontRow],
    embed_result: Option<&EmbedFontsResult>,
) -> FontGateReport {
    let mut unembedded_critical = Vec::new();
    let mut unembedded_benign = Vec::new();
    let mut unembedded_unused = Vec::new();

    let unused_set: HashSet<&str> = embed_result
        .map(|r| r.unused_unembedded.iter().map(String::as_str).collect())
        .unwrap_or_default();

    for row in rows {
        if row.emb {
            continue;
        }
        let clean = strip_subset_prefix(&row.name);
        if unused_set.contains(clean.as_str()) {
            unembedded_unused.push(clean);
        } else if BENIGN_UNEMBEDDED_LATIN.contains(&clean.as_str()) && row.font_type == "TrueType" {
            unembedded_benign.push(clean);
        } else {
            unembedded_critical.push(format!("{clean}({}/{})", row.font_type, row.encoding));
        }
    }

    let missing_glyphs = embed_result
        .map(|r| r.missing_glyphs.clone())
        .unwrap_or_default();
    let unhandled = embed_result
        .map(|r| r.unhandled.clone())
        .unwrap_or_default();
    let has_missing = !missing_glyphs.is_empty();
    let gate_passed = unembedded_critical.is_empty() && unhandled.is_empty() && !has_missing;

    let mut reasons = Vec::new();
    if !unembedded_critical.is_empty() {
        reasons.push(format!(
            "unembedded critical fonts: {}",
            unembedded_critical.join(", ")
        ));
    }
    if !unhandled.is_empty() {
        reasons.push(format!("unhandled fonts: {}", unhandled.join(", ")));
    }
    if has_missing {
        let keys: Vec<&str> = missing_glyphs.keys().map(String::as_str).collect();
        reasons.push(format!("missing glyphs in: {}", keys.join(", ")));
    }

    FontGateReport {
        gate_passed,
        total_fonts: rows.len(),
        embedded_count: rows.iter().filter(|r| r.emb).count(),
        unembedded_critical,
        unembedded_benign,
        unembedded_unused,
        missing_glyphs,
        unhandled,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn strip_subset_prefix_strips_six_uppercase_plus() {
        assert_eq!(
            strip_subset_prefix("/ABCDEF+FZXBSK--GBK1-0"),
            "FZXBSK--GBK1-0"
        );
        assert_eq!(strip_subset_prefix("FangSong_GB2312"), "FangSong_GB2312");
        assert!(has_subset_prefix("ABCDEF+Test"));
        assert!(!has_subset_prefix("abcDEF+Test"));
    }

    #[test]
    fn content_stream_parser_handles_comments_dicts_nested_parens_and_surrogates() {
        let stream = b"% /F9 12 Tf <4E2D> Tj\n\
            BT\n\
            /F1 12 Tf\n\
            /Span << /ActualText <516C> >> BDC\n\
            (\x4e\x2d(\x65\x87)) Tj\n\
            [ <6587> -20 <D840DC00> ] TJ\n\
            EMC\n\
            ET\n";
        let runs = iter_pdf_content_text_runs(stream);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].0, "/F1");
        assert_eq!(runs[0].1, vec![b"\x4e\x2d(\x65\x87)".to_vec()]);
        assert_eq!(runs[1].0, "/F1");
        assert_eq!(
            runs[1].1,
            vec![b"\x65\x87".to_vec(), b"\xD8\x40\xDC\x00".to_vec()]
        );

        let mut cps = BTreeSet::new();
        decode_utf16be_codepoints(&runs[1].1[1], &mut cps);
        assert!(cps.contains(&0x20000));
    }

    #[test]
    fn font_index_and_cff_detection_work_with_priority() {
        let dir = tempdir().unwrap();
        let primary = dir.path().join("primary");
        let extra = dir.path().join("extra");
        fs::create_dir_all(&primary).unwrap();
        fs::create_dir_all(&extra).unwrap();

        fs::write(primary.join("方正小标宋_GBK.TTF"), b"\x00\x01\x00\x00").unwrap();
        fs::write(extra.join("CustomCff.otf"), b"OTTO\x00\x0cdummy").unwrap();

        let idx = build_font_index(&[extra.clone(), primary.clone()]);
        assert_eq!(
            resolve_font_path("FZXBSK--GBK1-0", &idx, false),
            Some(primary.join("方正小标宋_GBK.TTF"))
        );
        assert_eq!(resolve_font_path("CustomCff", &idx, false), None);
        assert_eq!(
            resolve_font_path("CustomCff", &idx, true),
            Some(extra.join("CustomCff.otf"))
        );
    }

    #[test]
    fn evaluate_font_gate_allows_benign_and_unused_but_blocks_critical() {
        let rows = vec![
            PdfFontRow {
                name: "FZXBSK--GBK1-0".to_string(),
                font_type: "CID TrueType".to_string(),
                encoding: "Identity-H".to_string(),
                emb: true,
                sub: false,
                uni: true,
                object_id: 10,
            },
            PdfFontRow {
                name: "TimesNewRomanPSMT".to_string(),
                font_type: "TrueType".to_string(),
                encoding: "WinAnsi".to_string(),
                emb: false,
                sub: false,
                uni: false,
                object_id: 11,
            },
            PdfFontRow {
                name: "UnusedType0".to_string(),
                font_type: "CID TrueType".to_string(),
                encoding: "UniGB-UCS2-H".to_string(),
                emb: false,
                sub: false,
                uni: false,
                object_id: 12,
            },
        ];
        let embed = EmbedFontsResult {
            status: "ok".to_string(),
            modified: true,
            embedded: vec!["FZXBSK--GBK1-0(Type0)".to_string()],
            skipped_already_embedded: vec![],
            unmapped: vec![],
            unhandled: vec![],
            unused_unembedded: vec!["UnusedType0".to_string()],
            missing_glyphs: BTreeMap::new(),
        };
        let gate = evaluate_font_gate(&rows, Some(&embed));
        assert!(gate.gate_passed);
        assert_eq!(gate.unembedded_benign, vec!["TimesNewRomanPSMT"]);
        assert_eq!(gate.unembedded_unused, vec!["UnusedType0"]);

        let fail_rows = vec![PdfFontRow {
            name: "FangSong_GB2312".to_string(),
            font_type: "CID TrueType".to_string(),
            encoding: "UniGB-UCS2-H".to_string(),
            emb: false,
            sub: false,
            uni: false,
            object_id: 13,
        }];
        let fail_gate = evaluate_font_gate(&fail_rows, None);
        assert!(!fail_gate.gate_passed);
        assert_eq!(fail_gate.unembedded_critical.len(), 1);
    }

    #[test]
    fn windows_unicode_cmap_injection_builds_valid_sfnt_for_system_font_subset() {
        // 如本机存在系统任意 ttf 字体则顺手验证 subset + cmap 注入回读，否则构造最小 sfnt header 检查
        let candidate = Path::new("/System/Library/Fonts/Supplemental/Arial.ttf");
        if candidate.exists() {
            let sub = subset_truetype_latin(candidate).unwrap();
            let face = Face::parse(&sub, 0).unwrap();
            assert!(face.glyph_index('A').is_some());
            assert!(face.glyph_index('0').is_some());
        } else {
            let mut map = BTreeMap::new();
            map.insert(0x0041u16, 1u16);
            map.insert(0x0042u16, 2u16);
            let cmap = build_cmap_format4_table(&map);
            assert!(cmap.len() > 20);
        }
    }
}
