//! Dynamic Atrio: a Shelf file to Atrio's Biblioteca (`poni_core::isla_upload`).
//!
//! Each upload runs on a thread of its own that ends with it, one at a time
//! (the next waits on [`ONE_AT_A_TIME`]), so nothing is left running at rest.
//! A file up to `SINGLE_MAX` goes as one request read from disk as it goes
//! out; a bigger one in Atrio's parts, each read into one buffer (50 MB at
//! most) just before it goes. Progress reaches the UI thread at most once per
//! percent.

use crate::events::{AppEvent, EventSink};
use crate::services::http::{Body, Client, FetchError, Method, MtaGuard, Response};
use poni_core::isla_upload::{self as up, Multipart};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::HSTRING;
use windows::Storage::FileAccessMode;
use windows::Storage::StorageFile;
use windows::Storage::Streams::{Buffer, IRandomAccessStream, InputStreamOptions};

const USER_AGENT: &str = concat!("DynamicAtrio/", env!("CARGO_PKG_VERSION"));
/// Starting an upload and finishing one are small JSON calls.
const SMALL: Duration = Duration::from_secs(20);

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// What an upload tells the UI thread (the Shelf file's path first).
#[derive(Debug)]
pub enum UploadEvent {
    Progress(String, f32),
    Done(String),
    /// Why, in words for the notice.
    Failed(String, String),
}

/// Send `path` with the island's device token.
pub fn start(sink: EventSink, key: String, path: String) {
    let s = sink.clone();
    let p = path.clone();
    let spawned = std::thread::Builder::new().name("upload".into()).spawn(move || {
        let _com = MtaGuard::new();
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let ev = match send(&s, &key, &p) {
            Ok(()) => UploadEvent::Done(p.clone()),
            Err(Fail(why)) => UploadEvent::Failed(p.clone(), why),
        };
        s.send(AppEvent::Upload(ev));
    });
    if let Err(e) = spawned {
        crate::pwarn!("upload: no thread for it: {e}");
        sink.send(AppEvent::Upload(UploadEvent::Failed(path, "No se pudo empezar a subir.".into())));
    }
}

/// Why an upload stopped, in the notice's words.
struct Fail(String);

fn said(s: &str) -> Fail {
    Fail(s.to_string())
}

/// Long enough for a slow connection: a minute plus 100 KB a second.
fn budget(len: u64) -> Duration {
    Duration::from_secs(60 + len / 100_000)
}

/// A 2xx answer's body, or why not.
fn check(res: Result<Response, FetchError>) -> Result<String, Fail> {
    match res {
        Ok(r) if (200..300).contains(&r.status) => Ok(r.body),
        Ok(r) => {
            crate::pwarn!("upload: Atrio answered HTTP {}", r.status);
            Err(Fail(up::failure_words(Some(r.status), up::error_of(&r.body).as_deref())))
        }
        Err(e) => {
            crate::pwarn!("upload: no answer ({e})");
            Err(Fail(up::failure_words(None, None)))
        }
    }
}

/// Reports bytes sent as a share of the file, once per percent.
fn reporter(sink: EventSink, path: String, size: u64, start: u64, last: Arc<AtomicU32>) -> impl FnMut(u64) + Send + 'static {
    move |sent| {
        let permille = ((start + sent).min(size) * 1000 / size.max(1)) as u32;
        if permille >= last.load(Ordering::Relaxed) + 10 {
            last.store(permille, Ordering::Relaxed);
            sink.send(AppEvent::Upload(UploadEvent::Progress(path.clone(), permille as f32 / 1000.0)));
        }
    }
}

fn send(sink: &EventSink, key: &str, path: &str) -> Result<(), Fail> {
    let mime = up::mime_of(path).ok_or_else(|| said("Biblioteca solo guarda imágenes y videos."))?;
    let size = std::fs::metadata(path).map_err(|_| said("El archivo ya no está ahí."))?.len();
    if size == 0 {
        return Err(said("El archivo está vacío."));
    }
    if size > up::MAX_FILE {
        return Err(said("El archivo es demasiado grande para Atrio."));
    }
    let stream: IRandomAccessStream = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))
        .and_then(|op| op.get())
        .and_then(|f| f.OpenAsync(FileAccessMode::Read))
        .and_then(|op| op.get())
        .map_err(|e| {
            crate::pwarn!("upload: couldn't open the file ({e})");
            said("No se pudo abrir el archivo.")
        })?;
    let out = send_stream(sink, key, path, mime, size, &stream);
    let _ = stream.Close();
    out
}

fn send_stream(sink: &EventSink, key: &str, path: &str, mime: &str, size: u64, stream: &IRandomAccessStream) -> Result<(), Fail> {
    let client = Client::uncached(USER_AGENT).map_err(|_| said("No se pudo preparar la conexión."))?;
    let auth = format!("Bearer {key}");
    let name = up::file_name(path);
    let last = Arc::new(AtomicU32::new(0));
    let open = |at: u64| stream.GetInputStreamAt(at).map_err(|_| said("No se pudo leer el archivo."));

    if size <= up::SINGLE_MAX {
        let encoded = up::header_name(name);
        let headers = [("Authorization", auth.as_str()), ("X-Filename", encoded.as_str())];
        let body = Body::Stream(open(0)?, size);
        let res = client.send_body(Method::Post, &up::single_url(), &headers, body, mime, budget(size), reporter(sink.clone(), path.into(), size, 0, last));
        return check(res).map(|_| ());
    }

    let headers = [("Authorization", auth.as_str())];
    let started = check(client.send(Method::Post, &up::multipart_url(), &headers, Some(&up::multipart_body(name, mime, size)), SMALL))?;
    let m: Multipart = up::parse_multipart(&started, size).ok_or_else(|| said("Atrio respondió algo que la isla no entiende."))?;
    let mut parts = Vec::with_capacity(m.parts as usize);
    for n in 1..=m.parts {
        let (at, len) = up::part_range(&m, size, n);
        let len32 = u32::try_from(len).map_err(|_| said("Atrio pidió partes demasiado grandes."))?;
        let input = open(at)?;
        let read = Buffer::Create(len32)
            .and_then(|buf| input.ReadAsync(&buf, len32, InputStreamOptions::None))
            .and_then(|op| op.get())
            .map_err(|_| said("No se pudo leer el archivo."))?;
        if read.Length().unwrap_or(0) != len32 {
            return Err(said("El archivo cambió mientras se subía."));
        }
        let url = up::part_url(&m.id, n).ok_or_else(|| said("Atrio respondió algo que la isla no entiende."))?;
        let body = check(client.send_body(Method::Put, &url, &headers, Body::Buffer(read), "application/octet-stream", budget(len), reporter(sink.clone(), path.into(), size, at, last.clone())))?;
        parts.push(up::parse_part(&body).ok_or_else(|| said("Atrio respondió algo que la isla no entiende."))?);
    }
    let url = up::complete_url(&m.id).ok_or_else(|| said("Atrio respondió algo que la isla no entiende."))?;
    check(client.send(Method::Post, &url, &headers, Some(&up::complete_body(&parts)), SMALL)).map(|_| ())
}
