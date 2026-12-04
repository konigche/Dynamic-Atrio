//! Dynamic Atrio: a file on the Shelf goes to Atrio's Biblioteca (its media
//! library), with the island's device token: `POST /api/media` for a file up
//! to [`SINGLE_MAX`], parts of the size Atrio says (`/api/media/multipart`)
//! for a bigger one. Atrio takes images and videos only ([`mime_of`]).
//! The words and the parsing live here; `services::upload` sends.

use crate::oyenza::ATRIO;

/// Atrio's single-request limit (Workers cap request bodies at 100 MB).
pub const SINGLE_MAX: u64 = 90 * 1024 * 1024;
/// Atrio's largest file.
pub const MAX_FILE: u64 = 5 * 1024 * 1024 * 1024;

/// The media type Atrio's Biblioteca takes for this file, by its extension.
pub fn mime_of(path: &str) -> Option<&'static str> {
    let ext = path.rsplit(['/', '\\']).next()?.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "m4v" => "video/x-m4v",
        "mpg" | "mpeg" => "video/mpeg",
        _ => return None,
    })
}

/// The file's name, as Atrio shows it.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `X-Filename` is percent-encoded (Atrio decodes it), so any name fits a header.
pub fn header_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn single_url() -> String {
    format!("{ATRIO}/api/media")
}

pub fn multipart_url() -> String {
    format!("{ATRIO}/api/media/multipart")
}

pub fn part_url(id: &str, part: u32) -> Option<String> {
    valid_id(id).then(|| format!("{ATRIO}/api/media/multipart/{id}/{part}"))
}

pub fn complete_url(id: &str) -> Option<String> {
    valid_id(id).then(|| format!("{ATRIO}/api/media/multipart/{id}/complete"))
}

/// Atrio's ids (`med_...`): only these go into a URL.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// What starts a multipart upload.
pub fn multipart_body(name: &str, mime: &str, size: u64) -> String {
    serde_json::json!({ "filename": name, "mime": mime, "size": size }).to_string()
}

/// Atrio's answer to a multipart start: the upload's id and its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Multipart {
    pub id: String,
    pub part_size: u64,
    pub parts: u32,
}

pub fn parse_multipart(json: &str, size: u64) -> Option<Multipart> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let id = v.get("id")?.as_str()?.to_string();
    let part_size = v.get("partSize")?.as_u64().filter(|&p| p >= 5 * 1024 * 1024)?;
    let parts = v.get("parts")?.as_u64()?;
    // The parts have to cover the file exactly.
    if !valid_id(&id) || parts == 0 || parts > 10_000 || parts != size.div_ceil(part_size) {
        return None;
    }
    Some(Multipart { id, part_size, parts: parts as u32 })
}

/// Part `n` (from 1): where it starts in the file and how long it is.
pub fn part_range(m: &Multipart, size: u64, n: u32) -> (u64, u64) {
    let start = u64::from(n - 1) * m.part_size;
    (start, m.part_size.min(size.saturating_sub(start)))
}

/// One sent part, as Atrio answers it (R2's part number and etag).
pub fn parse_part(json: &str) -> Option<(u32, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let n = v.get("partNumber")?.as_u64()?;
    let etag = v.get("etag")?.as_str()?.to_string();
    Some((u32::try_from(n).ok()?, etag))
}

pub fn complete_body(parts: &[(u32, String)]) -> String {
    let list: Vec<_> = parts.iter().map(|(n, e)| serde_json::json!({ "partNumber": n, "etag": e })).collect();
    serde_json::json!({ "parts": list }).to_string()
}

/// Atrio's own reason when it refuses (`{ "error": "..." }`).
pub fn error_of(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("error")?.as_str().map(|s| s.chars().take(120).collect())
}

/// Where a Shelf file stands on its way to the Biblioteca.
#[derive(Clone, Debug, PartialEq)]
pub enum Up {
    /// Share sent so far, 0 to 1.
    Sending(f32),
    Done,
    Failed(String),
}

/// The small line under the tile.
pub fn caption(up: &Up) -> String {
    match up {
        Up::Sending(f) => format!("Subiendo {} %", (f.clamp(0.0, 1.0) * 100.0).floor() as u32),
        Up::Done => "En Biblioteca".into(),
        Up::Failed(_) => "No se subió".into(),
    }
}

/// Why it didn't go, in words for the notice.
pub fn failure_words(status: Option<u16>, said: Option<&str>) -> String {
    match status {
        Some(401) => "Atrio pidió volver a conectar la isla.".into(),
        Some(403) => "Tu cuenta de Atrio no puede subir a Biblioteca.".into(),
        Some(413) => "El archivo es demasiado grande para Atrio.".into(),
        Some(402) | Some(429) => said.map_or("Atrio no aceptó más archivos por ahora.".into(), str::to_string),
        Some(s) if s >= 500 => "Atrio no respondió bien. Inténtalo de nuevo en un rato.".into(),
        Some(_) => said.map_or("Atrio no aceptó el archivo.".into(), str::to_string),
        None => "No hubo conexión con Atrio. Inténtalo de nuevo.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_biblioteca_takes() {
        assert_eq!(mime_of(r"C:\Renders\Casa Lomas\sala.JPG"), Some("image/jpeg"));
        assert_eq!(mime_of("/x/y/reel.mov"), Some("video/quicktime"));
        assert_eq!(mime_of(r"C:\a\plano.pdf"), None);
        assert_eq!(mime_of(r"C:\a.b\sin_extension"), None);
        assert_eq!(mime_of(r"C:\a\.png"), Some("image/png"));
        assert_eq!(file_name(r"C:\Renders\sala final.png"), "sala final.png");
    }

    #[test]
    fn names_fit_a_header() {
        assert_eq!(header_name("sala final (2).png"), "sala%20final%20(2).png");
        assert_eq!(header_name("baño+1.jpg"), "ba%C3%B1o%2B1.jpg");
    }

    #[test]
    fn multipart_answers() {
        let size = 120 * 1024 * 1024;
        let m = parse_multipart(r#"{"id":"med_abc123","partSize":52428800,"parts":3}"#, size).unwrap();
        assert_eq!(m, Multipart { id: "med_abc123".into(), part_size: 52_428_800, parts: 3 });
        assert_eq!(part_range(&m, size, 1), (0, 52_428_800));
        assert_eq!(part_range(&m, size, 3), (104_857_600, size - 104_857_600));
        // Parts that don't cover the file, a bad id, tiny parts: refused.
        assert!(parse_multipart(r#"{"id":"med_abc123","partSize":52428800,"parts":2}"#, size).is_none());
        assert!(parse_multipart(r#"{"id":"../x","partSize":52428800,"parts":3}"#, size).is_none());
        assert!(parse_multipart(r#"{"id":"med_a","partSize":1000,"parts":125830}"#, size).is_none());
        assert_eq!(part_url("med_abc123", 2).as_deref(), Some("https://atrio.rastudio.com.mx/api/media/multipart/med_abc123/2"));
        assert!(part_url("med/../x", 1).is_none());
        assert_eq!(parse_part(r#"{"partNumber":2,"etag":"\"e2\""}"#), Some((2, "\"e2\"".into())));
        assert_eq!(complete_body(&[(1, "a".into()), (2, "b".into())]), r#"{"parts":[{"etag":"a","partNumber":1},{"etag":"b","partNumber":2}]}"#);
        assert_eq!(multipart_body("v.mp4", "video/mp4", 7), r#"{"filename":"v.mp4","mime":"video/mp4","size":7}"#);
    }

    #[test]
    fn words() {
        assert_eq!(caption(&Up::Sending(0.426)), "Subiendo 42 %");
        assert_eq!(caption(&Up::Done), "En Biblioteca");
        assert_eq!(error_of(r#"{"error":"Unsupported file type x"}"#).as_deref(), Some("Unsupported file type x"));
        assert_eq!(failure_words(Some(413), None), "El archivo es demasiado grande para Atrio.");
        assert_eq!(failure_words(None, None), "No hubo conexión con Atrio. Inténtalo de nuevo.");
    }
}
