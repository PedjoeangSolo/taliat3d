//! Server MCP (Model Context Protocol) tertanam di aplikasi (v1.6).
//!
//! Keputusan implementasi: manual kecil di atas std saja, tanpa SDK
//! resmi/dependensi baru. SDK Rust resmi menarik async runtime +
//! tumpukan HTTP besar untuk kebutuhan kita yang sempit (JSON-RPC 2.0
//! lewat HTTP POST, tanpa SSE), dan aplikasi ini targetnya HP kelas
//! Helio G99 dengan APK ~7 MB. Yang diimplementasikan patuh bentuk
//! streamable HTTP stateless: POST /mcp berisi satu pesan JSON-RPC
//! (batch juga diterima), notifikasi dijawab 202, GET dijawab 405
//! (tidak ada stream SSE dari server), tanpa Mcp-Session-Id.
//!
//! Keamanan: server default mati, hanya jalan saat toggle UI menyala,
//! semua request wajib token Bearer yang dibuat aplikasi (401 bila
//! salah), Host hanya IP literal/localhost/*.ts.net dan Origin browser
//! non-lokal ditolak (anti DNS-rebinding), batch + antrean perintah +
//! ukuran request + jumlah koneksi dibatasi, percobaan token salah
//! dibatasi lajunya per alamat IP, timeout baca wajar. Token tidak
//! pernah ditulis ke log. Transportnya HTTP polos (tidak terenkripsi):
//! hanya layak di Tailscale / Wi-Fi tepercaya.
//!
//! Threading: thread server hanya menerima request dan mengantrekan
//! perintah tool ke thread UI/render lewat channel; scene hanya
//! disentuh di thread UI (lihat App::drain_mcp), hasil dikembalikan
//! lewat channel balasan dengan timeout.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use taliat3d_core::{Brush, History, Scene, Vec3};

pub const MCP_PORT: u16 = 8765;
/// Kapasitas antrean perintah tool ke thread UI (channel terbatas).
pub const MCP_COMMAND_QUEUE: usize = 32;
const MAX_BATCH_ITEMS: usize = 32;
const MAX_REQUEST_BYTES: usize = 256 * 1024;
const MAX_CONNECTIONS: usize = 8;
/// Kegagalan token beruntun per IP sebelum alamat itu dikunci sementara.
const MAX_AUTH_FAILURES: u32 = 5;
const AUTH_LOCKOUT: Duration = Duration::from_secs(60);
const MAX_TRACKED_IPS: usize = 256;
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const TOOL_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OBJECTS: usize = 256;
const MAX_TOTAL_VERTICES: usize = 2_000_000;
const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;
const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

// ---------- JSON minimal (parser + serializer, batas kedalaman) ----------

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn obj(pairs: Vec<(&str, Json)>) -> Json {
        Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    pub fn is_obj(&self) -> bool {
        matches!(self, Json::Obj(_))
    }
    pub fn to_string_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => {
                if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
                    out.push_str(&format!("{}", *n as i64));
                } else if n.is_finite() {
                    out.push_str(&format!("{n}"));
                } else {
                    out.push_str("null");
                }
            }
            Json::Str(s) => write_json_string(s, out),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Obj(pairs) => {
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(k, out);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn parse_json(text: &str) -> Result<Json, String> {
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    let value = parse_value(bytes, &mut pos, 0)?;
    skip_ws(bytes, &mut pos);
    if pos != bytes.len() {
        return Err("data berlebih sesudah nilai JSON".into());
    }
    Ok(value)
}

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t' | b'\n' | b'\r') {
        *pos += 1;
    }
}

fn parse_value(bytes: &[u8], pos: &mut usize, depth: usize) -> Result<Json, String> {
    if depth > 64 {
        return Err("JSON terlalu dalam".into());
    }
    skip_ws(bytes, pos);
    let Some(&b) = bytes.get(*pos) else {
        return Err("JSON kosong/terpotong".into());
    };
    match b {
        b'{' => {
            *pos += 1;
            let mut pairs = Vec::new();
            skip_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b'}') {
                *pos += 1;
                return Ok(Json::Obj(pairs));
            }
            loop {
                skip_ws(bytes, pos);
                let key = match parse_value(bytes, pos, depth + 1)? {
                    Json::Str(s) => s,
                    _ => return Err("kunci objek harus string".into()),
                };
                skip_ws(bytes, pos);
                if bytes.get(*pos) != Some(&b':') {
                    return Err("diharapkan ':' di objek".into());
                }
                *pos += 1;
                let value = parse_value(bytes, pos, depth + 1)?;
                pairs.push((key, value));
                skip_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b'}') => {
                        *pos += 1;
                        return Ok(Json::Obj(pairs));
                    }
                    _ => return Err("diharapkan ',' atau '}' di objek".into()),
                }
            }
        }
        b'[' => {
            *pos += 1;
            let mut items = Vec::new();
            skip_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b']') {
                *pos += 1;
                return Ok(Json::Arr(items));
            }
            loop {
                items.push(parse_value(bytes, pos, depth + 1)?);
                skip_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b']') => {
                        *pos += 1;
                        return Ok(Json::Arr(items));
                    }
                    _ => return Err("diharapkan ',' atau ']' di array".into()),
                }
            }
        }
        b'"' => Ok(Json::Str(parse_string(bytes, pos)?)),
        b't' => parse_literal(bytes, pos, "true", Json::Bool(true)),
        b'f' => parse_literal(bytes, pos, "false", Json::Bool(false)),
        b'n' => parse_literal(bytes, pos, "null", Json::Null),
        b'-' | b'0'..=b'9' => parse_number(bytes, pos),
        _ => Err(format!("karakter JSON tak dikenal: {}", b as char)),
    }
}

fn parse_literal(
    bytes: &[u8],
    pos: &mut usize,
    literal: &str,
    value: Json,
) -> Result<Json, String> {
    if bytes[*pos..].starts_with(literal.as_bytes()) {
        *pos += literal.len();
        Ok(value)
    } else {
        Err(format!("literal JSON rusak, diharapkan {literal}"))
    }
}

fn parse_number(bytes: &[u8], pos: &mut usize) -> Result<Json, String> {
    let start = *pos;
    while *pos < bytes.len()
        && matches!(bytes[*pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
    {
        *pos += 1;
    }
    let text = std::str::from_utf8(&bytes[start..*pos]).map_err(|_| "angka rusak")?;
    let n: f64 = text.parse().map_err(|_| format!("angka rusak: {text}"))?;
    if !n.is_finite() {
        return Err("angka tidak finite".into());
    }
    Ok(Json::Num(n))
}

fn parse_string(bytes: &[u8], pos: &mut usize) -> Result<String, String> {
    // bytes[*pos] == '"'
    *pos += 1;
    let mut out = String::new();
    loop {
        let Some(&b) = bytes.get(*pos) else {
            return Err("string JSON terpotong".into());
        };
        match b {
            b'"' => {
                *pos += 1;
                return Ok(out);
            }
            b'\\' => {
                *pos += 1;
                let Some(&esc) = bytes.get(*pos) else {
                    return Err("escape string terpotong".into());
                };
                *pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hi = parse_hex4(bytes, pos)?;
                        if (0xD800..0xDC00).contains(&hi) {
                            // Pasangan surrogate: wajib diikuti \uDC00-\uDFFF.
                            if bytes.get(*pos) == Some(&b'\\')
                                && bytes.get(*pos + 1) == Some(&b'u')
                            {
                                *pos += 2;
                                let lo = parse_hex4(bytes, pos)?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return Err("surrogate rendah rusak".into());
                                }
                                let cp = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                                out.push(char::from_u32(cp).ok_or("code point rusak")?);
                            } else {
                                return Err("surrogate tinggi tanpa pasangan".into());
                            }
                        } else if (0xDC00..0xE000).contains(&hi) {
                            return Err("surrogate rendah tanpa pasangan".into());
                        } else {
                            out.push(char::from_u32(hi).ok_or("code point rusak")?);
                        }
                    }
                    _ => return Err("escape string tak dikenal".into()),
                }
            }
            0x00..=0x1F => return Err("karakter kontrol mentah di string".into()),
            _ => {
                // Satu karakter UTF-8 utuh (input sudah &str valid).
                let rest = std::str::from_utf8(&bytes[*pos..]).map_err(|_| "UTF-8 rusak")?;
                let c = rest.chars().next().ok_or("string terpotong")?;
                out.push(c);
                *pos += c.len_utf8();
            }
        }
    }
}

fn parse_hex4(bytes: &[u8], pos: &mut usize) -> Result<u32, String> {
    if *pos + 4 > bytes.len() {
        return Err("escape \\u terpotong".into());
    }
    let text = std::str::from_utf8(&bytes[*pos..*pos + 4]).map_err(|_| "escape \\u rusak")?;
    let value = u32::from_str_radix(text, 16).map_err(|_| "escape \\u rusak")?;
    *pos += 4;
    Ok(value)
}

// ---------- definisi tools ----------

fn schema_obj(props: Vec<(&str, Json)>, required: &[&str]) -> Json {
    Json::obj(vec![
        ("type", Json::Str("object".into())),
        ("properties", Json::obj(props)),
        (
            "required",
            Json::Arr(required.iter().map(|r| Json::Str(r.to_string())).collect()),
        ),
        ("additionalProperties", Json::Bool(false)),
    ])
}

fn vec3_schema(desc: &str) -> Json {
    Json::obj(vec![
        ("type", Json::Str("array".into())),
        (
            "items",
            Json::obj(vec![("type", Json::Str("number".into()))]),
        ),
        ("minItems", Json::Num(3.0)),
        ("maxItems", Json::Num(3.0)),
        ("description", Json::Str(desc.into())),
    ])
}

fn selector_props() -> Vec<(&'static str, Json)> {
    vec![
        (
            "index",
            Json::obj(vec![
                ("type", Json::Str("integer".into())),
                (
                    "description",
                    Json::Str("Indeks objek (dari scene_info). Kosong = objek aktif.".into()),
                ),
            ]),
        ),
        (
            "name",
            Json::obj(vec![
                ("type", Json::Str("string".into())),
                (
                    "description",
                    Json::Str("Nama objek persis. Kosong = objek aktif.".into()),
                ),
            ]),
        ),
    ]
}

pub fn tools_list() -> Json {
    let tool = |name: &str, desc: &str, schema: Json| {
        Json::obj(vec![
            ("name", Json::Str(name.into())),
            ("description", Json::Str(desc.into())),
            ("inputSchema", schema),
        ])
    };
    let mut transform_props = selector_props();
    transform_props.push(("position", vec3_schema("Posisi dunia [x,y,z].")));
    transform_props.push((
        "rotation_degrees",
        vec3_schema("Rotasi Euler XYZ dalam derajat [x,y,z]."),
    ));
    transform_props.push(("scale", vec3_schema("Skala per sumbu [x,y,z], > 0.")));
    let mut color_props = selector_props();
    color_props.push(("color", vec3_schema("Warna material RGB 0..1 [r,g,b].")));
    let mut sculpt_props = selector_props();
    sculpt_props.push((
        "brush",
        Json::obj(vec![
            ("type", Json::Str("string".into())),
            (
                "enum",
                Json::Arr(
                    [
                        "draw", "smooth", "grab", "inflate", "flatten", "crease", "pinch",
                        "clay", "snake_hook",
                    ]
                    .iter()
                    .map(|b| Json::Str(b.to_string()))
                    .collect(),
                ),
            ),
        ]),
    ));
    sculpt_props.push(("point", vec3_schema("Titik pusat brush di ruang dunia [x,y,z].")));
    sculpt_props.push((
        "radius",
        Json::obj(vec![("type", Json::Str("number".into()))]),
    ));
    sculpt_props.push((
        "strength",
        Json::obj(vec![("type", Json::Str("number".into()))]),
    ));
    sculpt_props.push((
        "delta",
        vec3_schema("Geseran dunia untuk brush grab [x,y,z]."),
    ));
    Json::obj(vec![(
        "tools",
        Json::Arr(vec![
            tool(
                "scene_info",
                "Daftar objek scene yang sedang dibuka: indeks, nama, jumlah vertex/segitiga, transform, warna, objek aktif.",
                schema_obj(vec![], &[]),
            ),
            tool(
                "add_primitive",
                "Tambah primitive baru sebagai objek aktif. Satu langkah undo.",
                schema_obj(
                    vec![
                        (
                            "type",
                            Json::obj(vec![
                                ("type", Json::Str("string".into())),
                                (
                                    "enum",
                                    Json::Arr(
                                        ["cube", "sphere", "cylinder", "cone", "plane", "torus"]
                                            .iter()
                                            .map(|t| Json::Str(t.to_string()))
                                            .collect(),
                                    ),
                                ),
                            ]),
                        ),
                        (
                            "name",
                            Json::obj(vec![("type", Json::Str("string".into()))]),
                        ),
                        ("position", vec3_schema("Posisi dunia [x,y,z].")),
                        (
                            "rotation_degrees",
                            vec3_schema("Rotasi Euler XYZ dalam derajat."),
                        ),
                        ("scale", vec3_schema("Skala per sumbu [x,y,z], > 0.")),
                        ("color", vec3_schema("Warna material RGB 0..1.")),
                    ],
                    &["type"],
                ),
            ),
            tool(
                "set_transform",
                "Ubah posisi/rotasi/skala satu objek (yang tidak diisi tetap). Satu langkah undo.",
                schema_obj(transform_props, &[]),
            ),
            tool(
                "set_color",
                "Ubah warna material satu objek. Satu langkah undo.",
                schema_obj(color_props, &["color"]),
            ),
            tool(
                "duplicate_object",
                "Duplikat objek (geser +0,3 X/Z, jadi aktif). Satu langkah undo.",
                schema_obj(selector_props(), &[]),
            ),
            tool(
                "delete_object",
                "Hapus objek. Objek terakhir tidak bisa dihapus. Satu langkah undo.",
                schema_obj(selector_props(), &[]),
            ),
            tool(
                "select_object",
                "Jadikan objek sebagai objek aktif.",
                schema_obj(selector_props(), &[]),
            ),
            tool(
                "sculpt",
                "Satu sapuan brush sculpt di titik dunia pada satu objek. Satu langkah undo.",
                schema_obj(sculpt_props, &["brush", "point"]),
            ),
            tool(
                "undo",
                "Batalkan perubahan terakhir (termasuk mutasi MCP sebelumnya).",
                schema_obj(vec![], &[]),
            ),
            tool(
                "redo",
                "Ulangi perubahan terakhir yang baru dibatalkan oleh undo.",
                schema_obj(vec![], &[]),
            ),
            tool(
                "subdivide",
                "Tambahkan detail mesh objek (bagi tiap segitiga jadi 4, maks 250.000 vertex). Satu langkah undo.",
                schema_obj(selector_props(), &[]),
            ),
            tool(
                "remesh",
                "Subdivisi + penghalusan Taubin pada objek agar topologi lebih rata untuk sculpt. Satu langkah undo.",
                schema_obj(selector_props(), &[]),
            ),
            tool(
                "mirror_object",
                "Buat objek baru hasil cermin terhadap bidang sumbu X/Y/Z. Satu langkah undo.",
                {
                    let mut props = selector_props();
                    props.push((
                        "axis",
                        Json::obj(vec![
                            ("type", Json::Str("string".into())),
                            (
                                "enum",
                                Json::Arr(vec![
                                    Json::Str("x".into()),
                                    Json::Str("y".into()),
                                    Json::Str("z".into()),
                                ]),
                            ),
                            ("description", Json::Str("Sumbu cermin: x, y, atau z".into())),
                        ]),
                    ));
                    schema_obj(props, &["axis"])
                },
            ),
            tool(
                "export_obj",
                "Ekspor seluruh scene sebagai teks Wavefront OBJ (transform diterapkan).",
                schema_obj(vec![], &[]),
            ),
            tool(
                "save_draft",
                "Simpan draft autosave sekarang (scene yang sama yang dimuat saat aplikasi dibuka lagi).",
                schema_obj(vec![], &[]),
            ),
        ]),
    )])
}

pub fn tool_names() -> Vec<&'static str> {
    vec![
        "scene_info",
        "add_primitive",
        "set_transform",
        "set_color",
        "duplicate_object",
        "delete_object",
        "select_object",
        "sculpt",
        "undo",
        "redo",
        "subdivide",
        "remesh",
        "mirror_object",
        "export_obj",
        "save_draft",
    ]
}

// ---------- eksekusi tool (thread UI saja) ----------

/// Efek samping yang harus dilakukan pemanggil (App) sebelum membalas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum McpEffect {
    None,
    /// Scene berubah: tandai dirty + autosave.
    SceneChanged,
    SaveDraft,
}

fn vec3_json(v: Vec3) -> Json {
    Json::Arr(v.iter().map(|c| Json::Num(*c as f64)).collect())
}

pub fn scene_info(scene: &Scene) -> Json {
    let objects: Vec<Json> = scene
        .objects
        .iter()
        .enumerate()
        .map(|(i, obj)| {
            Json::obj(vec![
                ("index", Json::Num(i as f64)),
                ("name", Json::Str(obj.name.clone())),
                ("vertices", Json::Num(obj.mesh.vertices.len() as f64)),
                ("triangles", Json::Num(obj.mesh.triangle_count() as f64)),
                ("position", vec3_json(obj.position)),
                ("rotation_radians", vec3_json(obj.rotation)),
                (
                    "rotation_degrees",
                    vec3_json(obj.rotation.map(|r| r.to_degrees())),
                ),
                ("scale", vec3_json(obj.scale)),
                ("color", vec3_json(obj.color)),
                ("has_texture", Json::Bool(obj.texture.is_some())),
                ("active", Json::Bool(i == scene.active)),
            ])
        })
        .collect();
    Json::obj(vec![
        ("object_count", Json::Num(scene.objects.len() as f64)),
        ("active_index", Json::Num(scene.active as f64)),
        (
            "total_vertices",
            Json::Num(
                scene
                    .objects
                    .iter()
                    .map(|o| o.mesh.vertices.len())
                    .sum::<usize>() as f64,
            ),
        ),
        ("objects", Json::Arr(objects)),
    ])
}

fn arg_vec3(args: &Json, key: &str) -> Result<Option<Vec3>, String> {
    let Some(value) = args.get(key) else {
        return Ok(None);
    };
    let arr = value
        .as_arr()
        .ok_or_else(|| format!("argumen '{key}' harus array [x,y,z]"))?;
    if arr.len() != 3 {
        return Err(format!("argumen '{key}' harus tepat 3 angka"));
    }
    let mut out = [0.0f32; 3];
    for (i, item) in arr.iter().enumerate() {
        let n = item
            .as_f64()
            .ok_or_else(|| format!("argumen '{key}[{i}]' harus angka finite"))?;
        if n.abs() > 1e6 {
            return Err(format!("argumen '{key}[{i}]' di luar jangkauan wajar"));
        }
        out[i] = n as f32;
    }
    Ok(Some(out))
}

fn arg_f32(args: &Json, key: &str, default: f32) -> Result<f32, String> {
    match args.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_f64()
            .map(|n| n as f32)
            .ok_or_else(|| format!("argumen '{key}' harus angka finite")),
    }
}

fn check_scale(scale: Vec3) -> Result<Vec3, String> {
    if scale.iter().any(|s| *s <= 0.0 || *s > 1000.0) {
        return Err("skala harus > 0 dan <= 1000 per sumbu".into());
    }
    Ok(scale)
}

fn check_color(color: Vec3) -> Result<Vec3, String> {
    if color.iter().any(|c| !(0.0..=1.0).contains(c)) {
        return Err("warna harus RGB 0..1".into());
    }
    Ok(color)
}

/// Pilih objek dari argumen index/name; kosong = aktif. Semua validasi
/// di sini, sebelum mutasi apa pun (atomik).
fn select_index(scene: &Scene, args: &Json) -> Result<usize, String> {
    if let Some(name) = args.get("name") {
        let name = name
            .as_str()
            .ok_or("argumen 'name' harus string")?;
        return scene
            .objects
            .iter()
            .position(|o| o.name == name)
            .ok_or_else(|| format!("objek bernama '{name}' tidak ada"));
    }
    if let Some(index) = args.get("index") {
        let n = index
            .as_f64()
            .ok_or("argumen 'index' harus bilangan bulat")?;
        if n.fract() != 0.0 || n < 0.0 || n >= scene.objects.len() as f64 {
            return Err(format!(
                "indeks objek {n} di luar 0..{}",
                scene.objects.len().saturating_sub(1)
            ));
        }
        return Ok(n as usize);
    }
    if scene.objects.is_empty() {
        return Err("scene kosong".into());
    }
    Ok(scene.active.min(scene.objects.len() - 1))
}

fn total_vertices(scene: &Scene) -> usize {
    scene.objects.iter().map(|o| o.mesh.vertices.len()).sum()
}

/// Jalankan satu tool terhadap scene. Mutasi yang berhasil = tepat
/// satu snapshot undo; argumen tidak valid = Err dan scene TIDAK
/// berubah sama sekali (semua validasi sebelum history.push).
pub fn execute_tool(
    scene: &mut Scene,
    history: &mut History,
    name: &str,
    args: &Json,
) -> Result<(Json, McpEffect), String> {
    if !args.is_obj() {
        return Err("arguments harus objek JSON".into());
    }
    match name {
        "scene_info" => Ok((scene_info(scene), McpEffect::None)),
        "add_primitive" => {
            let kind = args
                .get("type")
                .and_then(|v| v.as_str())
                .ok_or("argumen 'type' wajib: cube|sphere|cylinder|cone|plane|torus")?;
            if !matches!(
                kind,
                "cube" | "sphere" | "cylinder" | "cone" | "plane" | "torus"
            ) {
                return Err(format!("tipe primitive tak dikenal: {kind}"));
            }
            let obj_name = match args.get("name") {
                None => None,
                Some(v) => {
                    let s = v.as_str().ok_or("argumen 'name' harus string")?;
                    if s.is_empty() || s.len() > 64 || s.chars().any(|c| c.is_control()) {
                        return Err("nama objek harus 1..64 karakter tanpa kontrol".into());
                    }
                    Some(s.to_string())
                }
            };
            let position = arg_vec3(args, "position")?;
            let rotation = arg_vec3(args, "rotation_degrees")?
                .map(|d| d.map(|c| c.to_radians()));
            let scale = arg_vec3(args, "scale")?.map(check_scale).transpose()?;
            let color = arg_vec3(args, "color")?.map(check_color).transpose()?;
            if scene.objects.len() >= MAX_OBJECTS {
                return Err(format!("batas {MAX_OBJECTS} objek tercapai"));
            }
            if total_vertices(scene) >= MAX_TOTAL_VERTICES {
                return Err("batas total vertex scene tercapai".into());
            }
            history.push(scene);
            match kind {
                "cube" => scene.add_cube(),
                "sphere" => scene.add_sphere(),
                "cylinder" => scene.add_cylinder(),
                "cone" => scene.add_cone(),
                "plane" => scene.add_plane(),
                _ => scene.add_torus(),
            }
            if let Some(n) = obj_name {
                // Nama dibuat unik supaya select by name tidak ambigu.
                let mut unique = n.clone();
                let mut suffix = 2;
                while scene
                    .objects
                    .iter()
                    .enumerate()
                    .any(|(i, o)| i != scene.active && o.name == unique)
                {
                    unique = format!("{n}{suffix}");
                    suffix += 1;
                }
                scene.active_mut().name = unique;
            }
            let obj = scene.active_mut();
            if let Some(p) = position {
                obj.position = p;
            }
            if let Some(r) = rotation {
                obj.rotation = r;
            }
            if let Some(s) = scale {
                obj.scale = s;
            }
            if let Some(c) = color {
                obj.color = c;
            }
            Ok((scene_info(scene), McpEffect::SceneChanged))
        }
        "set_transform" => {
            let index = select_index(scene, args)?;
            let position = arg_vec3(args, "position")?;
            let rotation = match arg_vec3(args, "rotation_degrees")? {
                Some(d) => Some(d.map(|c| c.to_radians())),
                None => arg_vec3(args, "rotation")?,
            };
            let scale = arg_vec3(args, "scale")?.map(check_scale).transpose()?;
            if position.is_none() && rotation.is_none() && scale.is_none() {
                return Err("isi minimal satu: position, rotation_degrees, scale".into());
            }
            history.push(scene);
            let obj = &mut scene.objects[index];
            if let Some(p) = position {
                obj.position = p;
            }
            if let Some(r) = rotation {
                obj.rotation = r;
            }
            if let Some(s) = scale {
                obj.scale = s;
            }
            Ok((scene_info(scene), McpEffect::SceneChanged))
        }
        "set_color" => {
            let index = select_index(scene, args)?;
            let color = arg_vec3(args, "color")?
                .ok_or("argumen 'color' wajib [r,g,b] 0..1")?;
            let color = check_color(color)?;
            history.push(scene);
            scene.objects[index].color = color;
            Ok((scene_info(scene), McpEffect::SceneChanged))
        }
        "duplicate_object" => {
            let index = select_index(scene, args)?;
            if scene.objects.len() >= MAX_OBJECTS {
                return Err(format!("batas {MAX_OBJECTS} objek tercapai"));
            }
            if total_vertices(scene) + scene.objects[index].mesh.vertices.len()
                > MAX_TOTAL_VERTICES
            {
                return Err("batas total vertex scene tercapai".into());
            }
            history.push(scene);
            scene.active = index;
            if !scene.duplicate_active() {
                return Err("duplikat gagal".into());
            }
            Ok((scene_info(scene), McpEffect::SceneChanged))
        }
        "delete_object" => {
            let index = select_index(scene, args)?;
            if scene.objects.len() <= 1 {
                return Err("objek terakhir tidak bisa dihapus".into());
            }
            history.push(scene);
            scene.active = index;
            scene.delete_active();
            Ok((scene_info(scene), McpEffect::SceneChanged))
        }
        "select_object" => {
            let index = select_index(scene, args)?;
            scene.active = index;
            Ok((scene_info(scene), McpEffect::None))
        }
        "sculpt" => {
            let index = select_index(scene, args)?;
            let brush_name = args
                .get("brush")
                .and_then(|v| v.as_str())
                .ok_or("argumen 'brush' wajib")?;
            let brush = match brush_name {
                "draw" => Brush::Draw,
                "smooth" => Brush::Smooth,
                "grab" => Brush::Grab,
                "inflate" => Brush::Inflate,
                "flatten" => Brush::Flatten,
                "crease" => Brush::Crease,
                "pinch" => Brush::Pinch,
                "clay" => Brush::Clay,
                "snake_hook" => Brush::SnakeHook,
                other => return Err(format!("brush tak dikenal: {other}")),
            };
            let point = arg_vec3(args, "point")?
                .ok_or("argumen 'point' wajib [x,y,z] dunia")?;
            let radius = arg_f32(args, "radius", 0.45)?;
            if !(0.01..=5.0).contains(&radius) {
                return Err("radius harus 0,01..5".into());
            }
            let strength = arg_f32(args, "strength", 0.35)?;
            if !(-2.0..=2.0).contains(&strength) {
                return Err("strength harus -2..2".into());
            }
            let delta = arg_vec3(args, "delta")?.unwrap_or([0.0; 3]);
            if matches!(brush, Brush::Grab | Brush::SnakeHook) && delta == [0.0; 3] {
                return Err(format!("brush {brush_name} butuh 'delta' bukan nol"));
            }
            // Dunia -> lokal objek (affine: delta lewat selisih dua titik).
            let obj = &scene.objects[index];
            let center = taliat3d_core::inverse_transform_ray(obj, point, [1.0, 0.0, 0.0]).0;
            let origin_local =
                taliat3d_core::inverse_transform_ray(obj, obj.position, [1.0, 0.0, 0.0]).0;
            let delta_local = {
                let end = taliat3d_core::inverse_transform_ray(
                    obj,
                    [
                        obj.position[0] + delta[0],
                        obj.position[1] + delta[1],
                        obj.position[2] + delta[2],
                    ],
                    [1.0, 0.0, 0.0],
                )
                .0;
                [
                    end[0] - origin_local[0],
                    end[1] - origin_local[1],
                    end[2] - origin_local[2],
                ]
            };
            let avg_scale = (obj.scale[0] + obj.scale[1] + obj.scale[2]) / 3.0;
            let local_radius = radius / avg_scale.max(1e-6);
            let affected = obj
                .mesh
                .vertices
                .iter()
                .filter(|v| {
                    taliat3d_core::length(taliat3d_core::sub(v.position, center))
                        <= local_radius
                })
                .count();
            if affected == 0 {
                return Err("tidak ada vertex dalam radius brush di titik itu".into());
            }
            history.push(scene);
            taliat3d_core::sculpt(
                &mut scene.objects[index].mesh,
                center,
                local_radius,
                strength,
                brush,
                delta_local,
            );
            let mut info = scene_info(scene);
            if let Json::Obj(pairs) = &mut info {
                pairs.push(("affected_vertices".into(), Json::Num(affected as f64)));
            }
            Ok((info, McpEffect::SceneChanged))
        }
        "undo" => {
            if history.undo(scene) {
                Ok((scene_info(scene), McpEffect::SceneChanged))
            } else {
                Err("tidak ada yang bisa di-undo".into())
            }
        }
        "redo" => {
            if history.redo(scene) {
                Ok((scene_info(scene), McpEffect::SceneChanged))
            } else {
                Err("tidak ada yang bisa di-redo".into())
            }
        }
        "subdivide" => {
            let index = select_index(scene, args)?;
            let projected = total_vertices(scene)
                .saturating_add(scene.objects[index].mesh.vertices.len().saturating_mul(3));
            if projected > MAX_TOTAL_VERTICES {
                return Err("batas total vertex scene tercapai".into());
            }
            let prev_active = scene.active;
            let snapshot = scene.clone();
            scene.active = index;
            match scene.subdivide_active() {
                Ok(_) => {
                    history.push(&snapshot);
                    Ok((scene_info(scene), McpEffect::SceneChanged))
                }
                Err(e) => {
                    scene.active = prev_active;
                    Err(e)
                }
            }
        }
        "remesh" => {
            let index = select_index(scene, args)?;
            let projected = total_vertices(scene)
                .saturating_add(scene.objects[index].mesh.vertices.len().saturating_mul(3));
            if projected > MAX_TOTAL_VERTICES {
                return Err("batas total vertex scene tercapai".into());
            }
            let prev_active = scene.active;
            let snapshot = scene.clone();
            scene.active = index;
            match scene.remesh_active() {
                Ok(_) => {
                    history.push(&snapshot);
                    Ok((scene_info(scene), McpEffect::SceneChanged))
                }
                Err(e) => {
                    scene.active = prev_active;
                    Err(e)
                }
            }
        }
        "mirror_object" => {
            let index = select_index(scene, args)?;
            let axis_str = args
                .get("axis")
                .and_then(|v| v.as_str())
                .ok_or("argumen 'axis' wajib: x|y|z")?;
            let axis = match axis_str.to_ascii_lowercase().as_str() {
                "x" => taliat3d_core::Axis::X,
                "y" => taliat3d_core::Axis::Y,
                "z" => taliat3d_core::Axis::Z,
                other => return Err(format!("sumbu mirror tak dikenal: {other}")),
            };
            if scene.objects.len() >= MAX_OBJECTS {
                return Err(format!("batas {MAX_OBJECTS} objek tercapai"));
            }
            if total_vertices(scene) + scene.objects[index].mesh.vertices.len()
                > MAX_TOTAL_VERTICES
            {
                return Err("batas total vertex scene tercapai".into());
            }
            history.push(scene);
            scene.active = index;
            if !scene.mirror_active(axis) {
                return Err("mirror gagal".into());
            }
            Ok((scene_info(scene), McpEffect::SceneChanged))
        }
        "export_obj" => {
            let text = taliat3d_core::export_obj(scene);
            if text.len() > MAX_EXPORT_BYTES {
                return Err(format!(
                    "OBJ {} byte melebihi batas ekspor MCP {} byte; ekspor lewat menu File",
                    text.len(),
                    MAX_EXPORT_BYTES
                ));
            }
            Ok((
                Json::obj(vec![
                    ("format", Json::Str("obj".into())),
                    ("bytes", Json::Num(text.len() as f64)),
                    ("obj", Json::Str(text)),
                ]),
                McpEffect::None,
            ))
        }
        "save_draft" => Ok((
            Json::obj(vec![("saved", Json::Bool(true))]),
            McpEffect::SaveDraft,
        )),
        other => Err(format!("tool tak dikenal: {other}")),
    }
}

// ---------- JSON-RPC / protokol MCP ----------

/// Perintah tool yang diantrekan ke thread UI.
pub struct McpCommand {
    pub name: String,
    pub args: Json,
    pub reply: mpsc::Sender<Result<Json, String>>,
}

fn rpc_result(id: Json, result: Json) -> Json {
    Json::obj(vec![
        ("jsonrpc", Json::Str("2.0".into())),
        ("id", id),
        ("result", result),
    ])
}

fn rpc_error(id: Json, code: i64, message: &str) -> Json {
    Json::obj(vec![
        ("jsonrpc", Json::Str("2.0".into())),
        ("id", id),
        (
            "error",
            Json::obj(vec![
                ("code", Json::Num(code as f64)),
                ("message", Json::Str(message.into())),
            ]),
        ),
    ])
}

/// Tangani satu pesan JSON-RPC. None = notifikasi (tanpa balasan).
fn handle_rpc(msg: &Json, cmd_tx: &mpsc::SyncSender<McpCommand>) -> Option<Json> {
    if !msg.is_obj() {
        return Some(rpc_error(Json::Null, -32600, "Invalid Request: bukan objek"));
    }
    let id = msg.get("id").cloned();
    let Some(method) = msg.get("method").and_then(|m| m.as_str()) else {
        return Some(rpc_error(
            id.unwrap_or(Json::Null),
            -32600,
            "Invalid Request: method hilang",
        ));
    };
    // Notifikasi (tanpa id, atau method notifications/*): tanpa balasan.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let id = id.unwrap();
    let params = msg.get("params").cloned().unwrap_or(Json::obj(vec![]));
    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let version = if SUPPORTED_PROTOCOLS.contains(&requested) {
                requested
            } else {
                SUPPORTED_PROTOCOLS[0]
            };
            Some(rpc_result(
                id,
                Json::obj(vec![
                    ("protocolVersion", Json::Str(version.into())),
                    (
                        "capabilities",
                        Json::obj(vec![(
                            "tools",
                            Json::obj(vec![("listChanged", Json::Bool(false))]),
                        )]),
                    ),
                    (
                        "serverInfo",
                        Json::obj(vec![
                            ("name", Json::Str("taliat3d".into())),
                            (
                                "version",
                                Json::Str(env!("CARGO_PKG_VERSION").into()),
                            ),
                        ]),
                    ),
                    (
                        "instructions",
                        Json::Str(
                            "Server MCP tertanam Taliat3D di HP pemilik. Tools mengubah scene yang sedang dibuka dan terlihat real-time; tiap mutasi satu langkah undo. Mulai dengan scene_info."
                                .into(),
                        ),
                    ),
                ]),
            ))
        }
        "ping" => Some(rpc_result(id, Json::obj(vec![]))),
        "tools/list" => Some(rpc_result(id, tools_list())),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
                return Some(rpc_error(id, -32602, "Invalid params: name wajib"));
            };
            if !tool_names().contains(&name) {
                return Some(rpc_error(
                    id,
                    -32602,
                    &format!("Invalid params: tool tak dikenal: {name}"),
                ));
            }
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or(Json::obj(vec![]));
            if !args.is_obj() {
                return Some(rpc_error(
                    id,
                    -32602,
                    "Invalid params: arguments harus objek",
                ));
            }
            let (reply_tx, reply_rx) = mpsc::channel();
            let command = McpCommand {
                name: name.to_string(),
                args,
                reply: reply_tx,
            };
            match cmd_tx.try_send(command) {
                Ok(()) => {}
                Err(mpsc::TrySendError::Full(_)) => {
                    return Some(rpc_error(
                        id,
                        -32002,
                        "Server error: antrean perintah MCP penuh, coba lagi sebentar",
                    ));
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    return Some(rpc_error(id, -32603, "Internal error: aplikasi berhenti"));
                }
            }
            match reply_rx.recv_timeout(TOOL_TIMEOUT) {
                Ok(Ok(result)) => Some(rpc_result(
                    id,
                    Json::obj(vec![
                        (
                            "content",
                            Json::Arr(vec![Json::obj(vec![
                                ("type", Json::Str("text".into())),
                                ("text", Json::Str(result.to_string_compact())),
                            ])]),
                        ),
                        ("structuredContent", result),
                        ("isError", Json::Bool(false)),
                    ]),
                )),
                Ok(Err(message)) => Some(rpc_result(
                    id,
                    Json::obj(vec![
                        (
                            "content",
                            Json::Arr(vec![Json::obj(vec![
                                ("type", Json::Str("text".into())),
                                ("text", Json::Str(message)),
                            ])]),
                        ),
                        ("isError", Json::Bool(true)),
                    ]),
                )),
                Err(_) => Some(rpc_error(
                    id,
                    -32603,
                    "Internal error: aplikasi tidak menjawab (timeout)",
                )),
            }
        }
        other => Some(rpc_error(
            id,
            -32601,
            &format!("Method not found: {other}"),
        )),
    }
}

/// Tangani body HTTP: satu pesan atau batch. None = semua notifikasi
/// (HTTP 202). Err = body bukan JSON (parse error -32700).
fn handle_body(body: &str, cmd_tx: &mpsc::SyncSender<McpCommand>) -> Option<Json> {
    let parsed = match parse_json(body) {
        Ok(v) => v,
        Err(e) => {
            return Some(rpc_error(
                Json::Null,
                -32700,
                &format!("Parse error: {e}"),
            ))
        }
    };
    match parsed {
        Json::Arr(items) => {
            if items.is_empty() {
                return Some(rpc_error(Json::Null, -32600, "Invalid Request: batch kosong"));
            }
            if items.len() > MAX_BATCH_ITEMS {
                // Ditolak utuh sebelum item mana pun dieksekusi: scene
                // tidak berubah dan tidak ada undo kosong.
                return Some(rpc_error(
                    Json::Null,
                    -32600,
                    &format!(
                        "Invalid Request: batch {} item melebihi batas {MAX_BATCH_ITEMS}",
                        items.len()
                    ),
                ));
            }
            let responses: Vec<Json> = items
                .iter()
                .filter_map(|item| handle_rpc(item, cmd_tx))
                .collect();
            if responses.is_empty() {
                None
            } else {
                Some(Json::Arr(responses))
            }
        }
        single => handle_rpc(&single, cmd_tx),
    }
}

// ---------- server HTTP ----------

pub struct McpServer {
    pub port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl McpServer {
    /// Nyalakan server di 0.0.0.0:MCP_PORT (LAN + Tailscale sama-sama
    /// masuk; token yang menjaga). Err bila port dipakai.
    pub fn start(
        token: Arc<RwLock<String>>,
        cmd_tx: mpsc::SyncSender<McpCommand>,
    ) -> Result<Self, String> {
        Self::start_on(MCP_PORT, token, cmd_tx)
    }

    fn start_on(
        port: u16,
        token: Arc<RwLock<String>>,
        cmd_tx: mpsc::SyncSender<McpCommand>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(("0.0.0.0", port))
            .map_err(|e| format!("port {port} tidak bisa dibuka: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("listener nonblocking gagal: {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let connections = Arc::new(AtomicUsize::new(0));
        let auth_limiter = Arc::new(AuthLimiter::default());
        let handle = std::thread::Builder::new()
            .name("taliat3d-mcp".into())
            .spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, addr)) => {
                            if connections.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                                let mut stream = stream;
                                let _ = respond(&mut stream, 503, "Service Unavailable", None);
                                continue;
                            }
                            connections.fetch_add(1, Ordering::Relaxed);
                            let conn_token = token.clone();
                            let conn_tx = cmd_tx.clone();
                            let conn_limiter = auth_limiter.clone();
                            let conn_count = connections.clone();
                            let spawned = std::thread::Builder::new()
                                .name("taliat3d-mcp-conn".into())
                                .spawn(move || {
                                    handle_connection(stream, addr, &conn_token, &conn_tx, &conn_limiter);
                                    conn_count.fetch_sub(1, Ordering::Relaxed);
                                });
                            if spawned.is_err() {
                                connections.fetch_sub(1, Ordering::Relaxed);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            })
            .map_err(|e| format!("thread server MCP gagal: {e}"))?;
        Ok(Self {
            port,
            stop,
            handle: Some(handle),
        })
    }

    /// Matikan bersih: listener berhenti menerima; koneksi yang sedang
    /// jalan menyelesaikan request-nya (timeout baca 5 detik).
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    body: Option<&str>,
) -> std::io::Result<()> {
    let body = body.unwrap_or("");
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
        body.len(),
        if status == 405 {
            "Allow: POST\r\n"
        } else if status == 401 {
            "WWW-Authenticate: Bearer\r\n"
        } else if status == 429 {
            "Retry-After: 60\r\n"
        } else {
            ""
        }
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

fn token_matches(provided: &str, expected: &str) -> bool {
    // Bandingkan waktu-konstan atas panjang yang sama; panjang beda
    // tetap menghabiskan putaran sepanjang token asli.
    let provided = provided.as_bytes();
    let expected = expected.as_bytes();
    let mut diff = (provided.len() != expected.len()) as u8;
    for i in 0..expected.len() {
        diff |= provided.get(i).copied().unwrap_or(0) ^ expected[i];
    }
    diff == 0
}

/// Batas laju percobaan token salah per alamat IP sumber. Sesudah
/// MAX_AUTH_FAILURES kegagalan beruntun alamat dikunci AUTH_LOCKOUT;
/// token benar sebelum kunci tercapai mereset hitungan. Token tidak
/// pernah disimpan/dilog di sini, hanya alamat + jumlah percobaan.
#[derive(Default)]
struct AuthLimiter {
    state: Mutex<HashMap<IpAddr, AuthState>>,
}

struct AuthState {
    failures: u32,
    locked_until: Option<Instant>,
    last_seen: Instant,
}

impl AuthLimiter {
    /// Sisa kunci bila alamat sedang dikunci.
    fn locked_for(&self, ip: IpAddr) -> Option<Duration> {
        let now = Instant::now();
        let mut map = self.state.lock().ok()?;
        let entry = map.get_mut(&ip)?;
        match entry.locked_until {
            Some(until) if until > now => Some(until - now),
            Some(_) => {
                // Kunci lewat: mulai bersih.
                entry.failures = 0;
                entry.locked_until = None;
                None
            }
            None => None,
        }
    }

    /// Catat satu kegagalan; true bila kegagalan ini memicu kunci.
    fn record_failure(&self, ip: IpAddr) -> (u32, bool) {
        let now = Instant::now();
        let Ok(mut map) = self.state.lock() else {
            return (0, false);
        };
        if map.len() >= MAX_TRACKED_IPS && !map.contains_key(&ip) {
            // Buang entri lama yang tidak terkunci supaya peta tidak
            // tumbuh tanpa batas oleh IP sumber yang berganti-ganti.
            map.retain(|_, st| {
                st.locked_until.is_some_and(|u| u > now)
                    || now.duration_since(st.last_seen) < AUTH_LOCKOUT
            });
            if map.len() >= MAX_TRACKED_IPS {
                map.retain(|_, st| st.locked_until.is_some_and(|u| u > now));
            }
        }
        let entry = map.entry(ip).or_insert(AuthState {
            failures: 0,
            locked_until: None,
            last_seen: now,
        });
        entry.failures += 1;
        entry.last_seen = now;
        let locked = entry.failures >= MAX_AUTH_FAILURES;
        if locked {
            entry.locked_until = Some(now + AUTH_LOCKOUT);
        }
        (entry.failures, locked)
    }

    fn record_success(&self, ip: IpAddr) {
        if let Ok(mut map) = self.state.lock() {
            map.remove(&ip);
        }
    }
}

/// Host yang diterima: IP literal (v4/v6, port opsional), localhost,
/// atau nama Tailscale *.ts.net. Nama domain lain = ciri DNS-rebinding
/// (situs jahat mengarahkan domainnya ke IP HP ini), ditolak 403.
fn host_allowed(host_header: &str) -> bool {
    let host = host_header.trim();
    if host.is_empty() || host.len() > 260 || host.contains(char::is_whitespace) {
        return false;
    }
    // Bentuk [v6] atau [v6]:port.
    if let Some(rest) = host.strip_prefix('[') {
        let Some((inside, tail)) = rest.split_once(']') else {
            return false;
        };
        let port_ok = tail.is_empty()
            || tail
                .strip_prefix(':')
                .is_some_and(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
        return port_ok && inside.parse::<Ipv6Addr>().is_ok();
    }
    // IPv6 literal tanpa kurung (curl selalu mengurung, tapi terima).
    if host.parse::<Ipv6Addr>().is_ok() {
        return true;
    }
    // Pisahkan port opsional di ujung.
    let name = match host.rsplit_once(':') {
        Some((name, port)) => {
            if !port.parse::<u16>().is_ok_and(|n| n > 0) {
                return false;
            }
            name
        }
        None => host,
    };
    if name.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    let lower = lower.strip_suffix('.').unwrap_or(&lower);
    if lower == "localhost" {
        return true;
    }
    // *.ts.net dengan label DNS yang sah di depannya.
    let Some(prefix) = lower.strip_suffix(".ts.net") else {
        return false;
    };
    !prefix.is_empty()
        && prefix.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

fn handle_connection(
    mut stream: TcpStream,
    peer: SocketAddr,
    token: &Arc<RwLock<String>>,
    cmd_tx: &mpsc::SyncSender<McpCommand>,
    auth_limiter: &AuthLimiter,
) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    // Baca sampai header selesai, dibatasi ukuran total request.
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > MAX_REQUEST_BYTES {
            let _ = respond(&mut stream, 413, "Payload Too Large", None);
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return,
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let mut content_length: Option<usize> = None;
    let mut authorization: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut hosts: Vec<String> = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim().to_string();
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => content_length = value.parse().ok(),
                "authorization" => authorization = Some(value),
                "x-mcp-token" => authorization = Some(format!("Bearer {value}")),
                "origin" => origin = Some(value),
                "host" => hosts.push(value),
                _ => {}
            }
        }
    }
    // Anti DNS-rebinding lapis pertama: Host wajib IP literal,
    // localhost, atau *.ts.net (klien curl/MCP memakai IP Tailscale
    // atau nama ts.net, jadi tetap jalan). Host hilang/ganda/jahat
    // ditolak sebelum token diperiksa.
    if hosts.len() != 1 || !host_allowed(&hosts[0]) {
        crate::log(&format!(
            "MCP: request dari {} ditolak, Host tidak diizinkan",
            peer.ip()
        ));
        let _ = respond(&mut stream, 403, "Forbidden", None);
        return;
    }
    if path != "/mcp" {
        let _ = respond(
            &mut stream,
            404,
            "Not Found",
            Some(&rpc_error(Json::Null, -32600, "endpoint MCP adalah /mcp").to_string_compact()),
        );
        return;
    }
    if method != "POST" {
        // Streamable HTTP tanpa stream SSE dari server: GET = 405.
        let _ = respond(&mut stream, 405, "Method Not Allowed", None);
        return;
    }
    // Anti DNS-rebinding: browser dari origin non-lokal ditolak.
    // Klien MCP non-browser tidak mengirim Origin.
    if let Some(origin) = &origin {
        if !origin_allowed(origin) {
            let _ = respond(&mut stream, 403, "Forbidden", None);
            return;
        }
    }
    let provided = authorization
        .as_deref()
        .and_then(|a| a.strip_prefix("Bearer "))
        .unwrap_or("");
    // Alamat yang sedang dikunci karena token salah beruntun ditolak
    // 429 bahkan bila tokennya sekarang benar, sampai kunci lewat.
    if auth_limiter.locked_for(peer.ip()).is_some() {
        crate::log(&format!(
            "MCP: request dari {} ditolak, alamat terkunci sementara",
            peer.ip()
        ));
        let _ = respond(
            &mut stream,
            429,
            "Too Many Requests",
            Some(
                &rpc_error(
                    Json::Null,
                    -32003,
                    "terlalu banyak percobaan token salah, coba lagi nanti",
                )
                .to_string_compact(),
            ),
        );
        return;
    }
    let expected = token.read().map(|t| t.clone()).unwrap_or_default();
    if expected.is_empty() || !token_matches(provided, &expected) {
        let (failures, locked) = auth_limiter.record_failure(peer.ip());
        // Hanya alamat + jumlah percobaan yang dilog, tidak tokennya.
        crate::log(&format!(
            "MCP: token salah dari {} (percobaan beruntun ke-{failures}{})",
            peer.ip(),
            if locked { ", alamat dikunci sementara" } else { "" }
        ));
        let _ = respond(
            &mut stream,
            401,
            "Unauthorized",
            Some(
                &rpc_error(Json::Null, -32001, "token MCP salah atau hilang")
                    .to_string_compact(),
            ),
        );
        return;
    }
    auth_limiter.record_success(peer.ip());
    let Some(length) = content_length else {
        let _ = respond(&mut stream, 411, "Length Required", None);
        return;
    };
    if length > MAX_REQUEST_BYTES {
        let _ = respond(&mut stream, 413, "Payload Too Large", None);
        return;
    }
    let mut body = buf.split_off(header_end);
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(_) => return,
        }
        if body.len() > MAX_REQUEST_BYTES {
            let _ = respond(&mut stream, 413, "Payload Too Large", None);
            return;
        }
    }
    body.truncate(length);
    let body_text = String::from_utf8_lossy(&body);
    match handle_body(&body_text, cmd_tx) {
        Some(response) => {
            let _ = respond(&mut stream, 200, "OK", Some(&response.to_string_compact()));
        }
        None => {
            let _ = respond(&mut stream, 202, "Accepted", None);
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Token akses acak 128-bit hex dari /dev/urandom. Cadangan waktu+pid
/// hanya bila urandom tidak terbaca (tidak pernah di Android/Linux).
pub fn generate_token() -> String {
    let mut bytes = [0u8; 16];
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !filled {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
            ^ (std::process::id() as u128) << 64;
        bytes = seed.to_le_bytes();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn origin_allowed(origin: &str) -> bool {
    let rest = origin
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or(origin);
    let authority = rest.split('/').next().unwrap_or("");
    if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((inside, _)) = after_bracket.split_once(']') else {
            return false;
        };
        return inside == "::1";
    }
    let host = authority.split(':').next().unwrap_or("");
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Alamat IP lokal utama + Tailscale (trik UDP connect, tanpa mengirim paket).
/// Mencoba rute MagicDNS Tailscale (100.100.100.100:53) dulu agar IP 100.x
/// terdeteksi otomatis bila Tailscale aktif, lalu rute utama LAN/Wi-Fi.
pub fn local_addresses() -> Vec<String> {
    let mut out = Vec::new();
    for target in ["100.100.100.100:53", "8.8.8.8:80"] {
        if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if socket.connect(target).is_ok() {
                if let Ok(addr) = socket.local_addr() {
                    let ip = addr.ip().to_string();
                    if ip != "0.0.0.0" && !out.contains(&ip) {
                        out.push(ip);
                    }
                }
            }
        }
    }
    out
}

pub fn is_tailscale_ip(ip: &str) -> bool {
    // CGNAT 100.64.0.0/10 yang dipakai Tailscale.
    let parts: Vec<u8> = ip.split('.').filter_map(|p| p.parse().ok()).collect();
    parts.len() == 4 && parts[0] == 100 && (64..128).contains(&parts[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Jalankan "thread UI" palsu: terima perintah, eksekusi ke scene.
    fn fake_ui(
        scene: Scene,
    ) -> (
        mpsc::SyncSender<McpCommand>,
        Arc<Mutex<(Scene, History)>>,
        std::thread::JoinHandle<()>,
    ) {
        let (tx, rx) = mpsc::sync_channel::<McpCommand>(MCP_COMMAND_QUEUE);
        let state = Arc::new(Mutex::new((scene, History::new())));
        let worker_state = state.clone();
        let handle = std::thread::spawn(move || {
            while let Ok(command) = rx.recv() {
                let mut guard = worker_state.lock().unwrap();
                let (scene, history) = &mut *guard;
                let result =
                    execute_tool(scene, history, &command.name, &command.args)
                        .map(|(json, _effect)| json);
                let _ = command.reply.send(result);
            }
        });
        (tx, state, handle)
    }

    fn rpc(tx: &mpsc::SyncSender<McpCommand>, body: &str) -> Json {
        handle_body(body, tx).expect("respons JSON-RPC")
    }

    #[test]
    fn json_parse_and_stringify_roundtrip() {
        let value = parse_json(
            r#"{"a":[1,-2.5e2,true,null,"teks \"x\" é😀"],"b":{"c":"baris\nbaru"}}"#,
        )
        .unwrap();
        assert_eq!(value.get("a").unwrap().as_arr().unwrap().len(), 5);
        let again = parse_json(&value.to_string_compact()).unwrap();
        assert_eq!(value, again);
        assert!(parse_json("{rusak").is_err());
        assert!(parse_json("[1,]").is_err());
        assert!(parse_json("{\"a\":1} sampah").is_err());
    }

    #[test]
    fn protocol_initialize_list_call_and_errors() {
        let (tx, _state, _ui) = fake_ui(Scene::new());
        let init = rpc(
            &tx,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"tes","version":"0"}}}"#,
        );
        assert_eq!(
            init.get("result")
                .unwrap()
                .get("protocolVersion")
                .unwrap()
                .as_str(),
            Some("2025-03-26")
        );
        assert_eq!(
            init.get("result")
                .unwrap()
                .get("serverInfo")
                .unwrap()
                .get("name")
                .unwrap()
                .as_str(),
            Some("taliat3d")
        );
        // Notifikasi tidak dibalas.
        assert!(handle_body(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &tx
        )
        .is_none());
        let list = rpc(&tx, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
        let tools = list
            .get("result")
            .unwrap()
            .get("tools")
            .unwrap()
            .as_arr()
            .unwrap();
        assert_eq!(tools.len(), tool_names().len());
        assert!(tools
            .iter()
            .all(|t| t.get("inputSchema").unwrap().is_obj()));
        // Method tak dikenal, tool tak dikenal, JSON rusak.
        let unknown = rpc(&tx, r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#);
        assert_eq!(
            unknown.get("error").unwrap().get("code").unwrap().as_f64(),
            Some(-32601.0)
        );
        let bad_tool = rpc(
            &tx,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"terbang","arguments":{}}}"#,
        );
        assert_eq!(
            bad_tool.get("error").unwrap().get("code").unwrap().as_f64(),
            Some(-32602.0)
        );
        let parse_err = rpc(&tx, "{bukan json");
        assert_eq!(
            parse_err.get("error").unwrap().get("code").unwrap().as_f64(),
            Some(-32700.0)
        );
        let ping = rpc(&tx, r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#);
        assert!(ping.get("result").unwrap().is_obj());
    }

    #[test]
    fn tools_call_mutates_scene_and_undo_restores() {
        let (tx, state, _ui) = fake_ui(Scene::new());
        let before = rpc(
            &tx,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"scene_info","arguments":{}}}"#,
        );
        let count_before = before
            .get("result")
            .unwrap()
            .get("structuredContent")
            .unwrap()
            .get("object_count")
            .unwrap()
            .as_f64()
            .unwrap();
        let added = rpc(
            &tx,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_primitive","arguments":{"type":"cube","name":"KotakAI","position":[2,0.5,0],"color":[1,0,0]}}}"#,
        );
        let info = added
            .get("result")
            .unwrap()
            .get("structuredContent")
            .unwrap();
        assert_eq!(
            info.get("object_count").unwrap().as_f64(),
            Some(count_before + 1.0)
        );
        let objects = info.get("objects").unwrap().as_arr().unwrap();
        let kotak = objects
            .iter()
            .find(|o| o.get("name").unwrap().as_str() == Some("KotakAI"))
            .expect("kubus AI ada");
        assert_eq!(kotak.get("active").unwrap(), &Json::Bool(true));
        // Undo mengembalikan jumlah objek.
        let undone = rpc(
            &tx,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"undo","arguments":{}}}"#,
        );
        assert_eq!(
            undone
                .get("result")
                .unwrap()
                .get("structuredContent")
                .unwrap()
                .get("object_count")
                .unwrap()
                .as_f64(),
            Some(count_before)
        );
        assert_eq!(state.lock().unwrap().0.objects.len() as f64, count_before);
    }

    #[test]
    fn invalid_arguments_do_not_change_scene() {
        let mut scene = Scene::new();
        let mut history = History::new();
        let snapshot = scene.clone();
        for (name, args) in [
            ("add_primitive", r#"{"type":"piramida"}"#),
            ("add_primitive", r#"{"type":"cube","scale":[0,1,1]}"#),
            ("add_primitive", r#"{"type":"cube","color":[2,0,0]}"#),
            ("set_transform", r#"{"index":99,"position":[0,0,0]}"#),
            ("set_color", r#"{"color":[0,0]}"#),
            ("delete_object", r#"{"index":0}"#), // objek terakhir
            (
                "sculpt",
                r#"{"brush":"draw","point":[100,100,100],"radius":0.5}"#,
            ),
            ("sculpt", r#"{"brush":"laser","point":[0,1,0]}"#),
        ] {
            let args = parse_json(args).unwrap();
            assert!(
                execute_tool(&mut scene, &mut history, name, &args).is_err(),
                "{name} {args:?} harus ditolak"
            );
            assert_eq!(scene, snapshot, "scene berubah oleh {name} yang ditolak");
        }
        // Tidak ada snapshot undo kosong dari kegagalan di atas.
        assert!(execute_tool(
            &mut scene,
            &mut history,
            "undo",
            &parse_json("{}").unwrap()
        )
        .is_err());
    }

    #[test]
    fn sculpt_and_export_and_select_work() {
        let mut scene = Scene::new();
        let mut history = History::new();
        let args = parse_json(
            r#"{"brush":"inflate","point":[0,1,0],"radius":0.8,"strength":0.2}"#,
        )
        .unwrap();
        let (info, effect) = execute_tool(&mut scene, &mut history, "sculpt", &args).unwrap();
        assert_eq!(effect, McpEffect::SceneChanged);
        assert!(
            info.get("affected_vertices").unwrap().as_f64().unwrap() > 0.0
        );
        let (export, _) = execute_tool(
            &mut scene,
            &mut history,
            "export_obj",
            &parse_json("{}").unwrap(),
        )
        .unwrap();
        assert!(export
            .get("obj")
            .unwrap()
            .as_str()
            .unwrap()
            .contains("\nv "));
        let (_, effect) = execute_tool(
            &mut scene,
            &mut history,
            "save_draft",
            &parse_json("{}").unwrap(),
        )
        .unwrap();
        assert_eq!(effect, McpEffect::SaveDraft);
    }

    fn http_post(port: u16, token: Option<&str>, body: &str) -> (u16, String) {
        http_post_headers(port, token, body, "127.0.0.1", "")
    }

    fn http_post_headers(
        port: u16,
        token: Option<&str>,
        body: &str,
        host: &str,
        extra_headers: &str,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let auth = token
            .map(|t| format!("Authorization: Bearer {t}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{auth}{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let status: u16 = response
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, response)
    }

    #[test]
    fn http_server_rejects_wrong_token_and_serves_tools() {
        // Port acak bebas: bind 0 dulu untuk tahu port kosong.
        let probe = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let token = Arc::new(RwLock::new("token-tes-rahasia".to_string()));
        let (tx, _state, _ui) = fake_ui(Scene::new());
        let server = McpServer::start_on(port, token, tx).unwrap();

        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
        let (status, _) = http_post(port, None, init);
        assert_eq!(status, 401, "tanpa token harus 401");
        let (status, _) = http_post(port, Some("salah"), init);
        assert_eq!(status, 401, "token salah harus 401");
        let (status, body) = http_post(port, Some("token-tes-rahasia"), init);
        assert_eq!(status, 200);
        assert!(body.contains("taliat3d"), "{body}");
        let (status, body) = http_post(
            port,
            Some("token-tes-rahasia"),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_primitive","arguments":{"type":"torus","position":[0,1.5,0]}}}"#,
        );
        assert_eq!(status, 200);
        assert!(body.contains("Torus"), "{body}");
        // Notifikasi -> 202 tanpa body.
        let (status, _) = http_post(
            port,
            Some("token-tes-rahasia"),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert_eq!(status, 202);
        server.stop();
    }

    #[test]
    fn host_allowlist_only_ip_localhost_and_tailscale() {
        for good in [
            "127.0.0.1",
            "127.0.0.1:8765",
            "100.101.102.103:8765",
            "192.168.1.5:8765",
            "[::1]",
            "[::1]:8765",
            "[fd7a:115c:a1e0::1]:8765",
            "localhost",
            "localhost:8765",
            "pova7.tail1234.ts.net",
            "pova7.tail1234.ts.net:8765",
        ] {
            assert!(host_allowed(good), "Host {good} harus diterima");
        }
        for bad in [
            "",
            "evil.example.com",
            "evil.example.com:8765",
            "ts.net",
            "evilts.net",
            "pova7.ts.net.evil.example.com",
            "-jahat.ts.net",
            "jahat-.ts.net",
            "999.1.1.1",
            "127.0.0.1:0",
            "127.0.0.1:bukanport",
            "127.0.0.1:99999",
            "[::1",
            "local host",
        ] {
            assert!(!host_allowed(bad), "Host {bad} harus ditolak");
        }
    }

    #[test]
    fn http_rejects_evil_host_and_origin_but_accepts_tailscale_host() {
        let probe = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let token = Arc::new(RwLock::new("token-tes-rahasia".to_string()));
        let (tx, _state, _ui) = fake_ui(Scene::new());
        let server = McpServer::start_on(port, token, tx).unwrap();
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
        // Host domain jahat: 403 walau token benar (DNS-rebinding).
        let (status, _) = http_post_headers(
            port,
            Some("token-tes-rahasia"),
            init,
            "evil.example.com:8765",
            "",
        );
        assert_eq!(status, 403, "Host jahat harus 403");
        // Origin browser non-lokal: 403 walau Host + token benar.
        let (status, _) = http_post_headers(
            port,
            Some("token-tes-rahasia"),
            init,
            "127.0.0.1",
            "Origin: https://evil.example.com\r\n",
        );
        assert_eq!(status, 403, "Origin jahat harus 403");
        // Host nama Tailscale + IP Tailscale: jalan seperti klien biasa.
        let (status, _) = http_post_headers(
            port,
            Some("token-tes-rahasia"),
            init,
            "pova7.tail1234.ts.net:8765",
            "",
        );
        assert_eq!(status, 200, "Host *.ts.net harus diterima");
        let (status, _) = http_post_headers(
            port,
            Some("token-tes-rahasia"),
            init,
            "100.101.102.103:8765",
            "",
        );
        assert_eq!(status, 200, "Host IP Tailscale harus diterima");
        server.stop();
    }

    #[test]
    fn oversized_batch_rejected_without_changing_scene() {
        let (tx, state, _ui) = fake_ui(Scene::new());
        let before = state.lock().unwrap().0.objects.len();
        let item = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"add_primitive","arguments":{"type":"cube"}}}"#;
        let batch = format!("[{}]", vec![item; MAX_BATCH_ITEMS + 1].join(","));
        let response = rpc(&tx, &batch);
        assert_eq!(
            response.get("error").unwrap().get("code").unwrap().as_f64(),
            Some(-32600.0),
            "batch melebihi cap harus error JSON-RPC: {response:?}"
        );
        assert_eq!(
            state.lock().unwrap().0.objects.len(),
            before,
            "scene tidak boleh berubah oleh batch yang ditolak"
        );
        // Batch tepat di batas tetap jalan.
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let batch = format!("[{}]", vec![ping; MAX_BATCH_ITEMS].join(","));
        let response = rpc(&tx, &batch);
        assert_eq!(response.as_arr().unwrap().len(), MAX_BATCH_ITEMS);
    }

    #[test]
    fn repeated_wrong_token_is_rate_limited_per_ip() {
        let probe = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let token = Arc::new(RwLock::new("token-tes-rahasia".to_string()));
        let (tx, _state, _ui) = fake_ui(Scene::new());
        let server = McpServer::start_on(port, token, tx).unwrap();
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
        for i in 0..MAX_AUTH_FAILURES {
            let (status, _) = http_post(port, Some("salah"), init);
            assert_eq!(status, 401, "percobaan salah ke-{} harus 401", i + 1);
        }
        // Sesudah batas: 429, bahkan dengan token yang benar.
        let (status, body) = http_post(port, Some("token-tes-rahasia"), init);
        assert_eq!(status, 429, "alamat terkunci harus 429: {body}");
        assert!(body.contains("Retry-After"), "{body}");
        server.stop();
    }

    #[test]
    fn token_generation_and_matching() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert!(token_matches(&a, &a));
        assert!(!token_matches(&b, &a));
        assert!(!token_matches("", &a));
        assert!(is_tailscale_ip("100.101.102.103"));
        assert!(!is_tailscale_ip("192.168.1.5"));
        assert!(!is_tailscale_ip("100.200.1.1"));
    }

    #[test]
    fn origin_allowed_supports_ipv6_loopback_and_rejects_external() {
        assert!(origin_allowed("http://localhost:8765"));
        assert!(origin_allowed("http://127.0.0.1:3000"));
        assert!(origin_allowed("http://[::1]:8765"));
        assert!(origin_allowed("http://[::1]"));
        assert!(!origin_allowed("https://evil.example"));
        assert!(!origin_allowed("http://[::2]:8765"));
        assert!(!origin_allowed("http://[broken"));
    }

    #[test]
    fn mcp_redo_subdivide_remesh_mirror_and_snake_hook_validation() {
        let mut scene = Scene::new();
        let mut history = History::new();
        let initial_verts = scene.objects[0].mesh.vertices.len();

        // snake_hook tanpa delta ditolak.
        let err = execute_tool(
            &mut scene,
            &mut history,
            "sculpt",
            &Json::obj(vec![
                ("brush", Json::Str("snake_hook".into())),
                ("point", Json::Arr(vec![Json::Num(0.0), Json::Num(0.0), Json::Num(1.0)])),
            ]),
        );
        assert!(err.is_err());

        // subdivide -> vertex bertambah, undo -> kembali, redo -> bertambah lagi.
        let (_, eff) = execute_tool(&mut scene, &mut history, "subdivide", &Json::obj(vec![]))
            .expect("subdivide berhasil");
        assert_eq!(eff, McpEffect::SceneChanged);
        let sub_verts = scene.objects[0].mesh.vertices.len();
        assert!(sub_verts > initial_verts);

        execute_tool(&mut scene, &mut history, "undo", &Json::obj(vec![])).expect("undo");
        assert_eq!(scene.objects[0].mesh.vertices.len(), initial_verts);

        execute_tool(&mut scene, &mut history, "redo", &Json::obj(vec![])).expect("redo");
        assert_eq!(scene.objects[0].mesh.vertices.len(), sub_verts);

        // remesh berhasil.
        execute_tool(&mut scene, &mut history, "remesh", &Json::obj(vec![]))
            .expect("remesh berhasil");
        assert!(scene.objects[0].mesh.vertices.len() > sub_verts);

        // mirror_object menambah objek baru.
        let count_before = scene.objects.len();
        execute_tool(
            &mut scene,
            &mut history,
            "mirror_object",
            &Json::obj(vec![("axis", Json::Str("x".into()))]),
        )
        .expect("mirror_object berhasil");
        assert_eq!(scene.objects.len(), count_before + 1);
    }
}
