//! Gives the page the bytes of files. They come over a connection inside this
//! computer, in a stream: a page cannot hold a file of gigabytes in one piece.
//! Only who knows the key of this start of the app gets an answer, and nothing
//! can be written.

use std::io::SeekFrom;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde::{Deserialize, Serialize};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::net::TcpListener;
use tokio_util::io::ReaderStream;

use crate::{archive, folders, remote};

/// The same one each time if it is free: the viewer knows a model that it has
/// kept by its address.
const PORT: u16 = 38_417;
/// Bytes that are read from the disk at a time.
const STEP: usize = 1 << 20;
/// The page of the app, and of its development server.
const PAGES: [&str; 4] = ["http://tauri.localhost", "https://tauri.localhost", "tauri://localhost", "http://localhost:1420"];

/// Where the page finds a file: `base`/name?path=…&signature=key. The viewer
/// leaves a signature out of the address by which it knows a model again.
/// With `HERE` behind the key only files are given that are on this computer.
#[derive(Clone, Serialize)]
pub struct Address {
    base: String,
    key: String,
}

/// A picture that nobody asked for is not worth a download from the cloud.
const HERE: &str = "-here";

struct Gate {
    key: String,
    hosts: [String; 2],
}

#[derive(Deserialize)]
struct Wanted {
    path: PathBuf,
    signature: String,
}

pub async fn serve() -> std::io::Result<Address> {
    let at = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let listener = match TcpListener::bind(at(PORT)).await {
        Ok(listener) => listener,
        Err(_) => TcpListener::bind(at(0)).await?,
    };
    let port = listener.local_addr()?.port();
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    let key: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let gate = Gate { key: key.clone(), hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")] };
    let router = Router::new().fallback(answer).with_state(Arc::new(gate));
    tauri::async_runtime::spawn(async move { axum::serve(listener, router).await });
    Ok(Address { base: format!("http://127.0.0.1:{port}"), key })
}

async fn answer(State(gate): State<Arc<Gate>>, method: Method, headers: HeaderMap, wanted: Result<Query<Wanted>, QueryRejection>) -> Response {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let origin = text(header::ORIGIN);
    // A web site that gives itself the address of this computer still sends its own name.
    let is_here = text(header::HOST).is_some_and(|host| gate.hosts.iter().any(|own| own == host));
    if !is_here || origin.is_some_and(|origin| !PAGES.contains(&origin)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = match (method.as_str(), wanted) {
        ("OPTIONS", _) => StatusCode::NO_CONTENT.into_response(),
        ("GET" | "HEAD", Ok(Query(wanted))) if is_same(wanted.signature.strip_suffix(HERE).unwrap_or(&wanted.signature), &gate.key) => {
            if wanted.signature.ends_with(HERE) && is_away(&wanted.path).await {
                StatusCode::CONFLICT.into_response()
            } else {
                file(&wanted.path, text(header::RANGE), text(header::IF_NONE_MATCH), method == Method::HEAD).await.unwrap_or_else(refuse)
            }
        }
        ("GET" | "HEAD", _) => StatusCode::FORBIDDEN.into_response(),
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    };
    let mut set = |name: &'static str, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            response.headers_mut().insert(name, value);
        }
    };
    if let Some(origin) = origin {
        set("access-control-allow-origin", origin);
        set("access-control-allow-headers", "range, if-none-match");
        set("access-control-expose-headers", "accept-ranges, content-length, content-range, etag, last-modified");
        set("access-control-allow-private-network", "true");
        set("vary", "origin");
    }
    set("cross-origin-resource-policy", "cross-origin");
    set("x-content-type-options", "nosniff");
    response
}

/// Takes as long for a wrong key as for the right one.
fn is_same(given: &str, key: &str) -> bool {
    given.len() == key.len() && given.bytes().zip(key.bytes()).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0
}

/// Whether its content is only in the cloud. It is not opened for that.
async fn is_away(path: &Path) -> bool {
    !remote::is_remote(path) && tokio::fs::metadata(path).await.is_ok_and(|about| folders::is_online(&about))
}

fn refuse(error: std::io::Error) -> Response {
    let status = match error.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
        std::io::ErrorKind::PermissionDenied => StatusCode::FORBIDDEN,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    status.into_response()
}

/// The file that a path inside of an archive was unpacked to. Other answers do not wait for it.
async fn unpacked(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let path = path.to_path_buf();
    let found = tokio::task::spawn_blocking(move || archive::real(&path)).await.map_err(std::io::Error::other)?;
    found.map(Some).map_err(std::io::Error::other)
}

async fn file(path: &Path, range: Option<&str>, known: Option<&str>, is_head: bool) -> std::io::Result<Response> {
    let is_remote = remote::is_remote(path);
    if !path.is_absolute() && !is_remote {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let unpacked = if is_remote || archive::may_be_inside(path) { unpacked(path).await? } else { None };
    let mut file = File::open(unpacked.as_deref().unwrap_or(path)).await?;
    let about = file.metadata().await?;
    if !about.is_file() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let size = about.len();
    let changed = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis());
    let version = format!("\"{size}-{changed}\"");
    let builder = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONTENT_TYPE, kind_of(path))
        .header(header::ETAG, &version);
    let done = |builder: axum::http::response::Builder, body| builder.body(body).map_err(std::io::Error::other);
    if known == Some(version.as_str()) {
        return done(builder.status(StatusCode::NOT_MODIFIED), Body::empty());
    }
    let (builder, start, length) = match range.map_or(Range::All, |range| part(range, size)) {
        Range::All => (builder.status(StatusCode::OK), 0, size),
        Range::Part(start, end) => {
            let place = format!("bytes {start}-{end}/{size}");
            (builder.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, place), start, end - start + 1)
        }
        Range::Outside => {
            let builder = builder.status(StatusCode::RANGE_NOT_SATISFIABLE).header(header::CONTENT_RANGE, format!("bytes */{size}"));
            return done(builder, Body::empty());
        }
    };
    let builder = builder.header(header::CONTENT_LENGTH, length);
    if is_head {
        return done(builder, Body::empty());
    }
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await?;
    }
    let step = usize::try_from(length).unwrap_or(STEP).clamp(1, STEP);
    done(builder, Body::from_stream(ReaderStream::with_capacity(file.take(length), step)))
}

#[derive(Debug, PartialEq)]
enum Range {
    All,
    /// The first and the last byte.
    Part(u64, u64),
    Outside,
}

/// What `bytes=…` asks for. Anything but one plain range gets the whole file.
fn part(range: &str, size: u64) -> Range {
    let Some((first, last)) = range.trim().strip_prefix("bytes=").and_then(|range| range.split_once('-')) else { return Range::All };
    match (first.parse::<u64>().ok(), last.parse::<u64>().ok()) {
        (None, Some(0)) if first.is_empty() => Range::Outside,
        (None, Some(_)) if first.is_empty() && size == 0 => Range::Outside,
        (None, Some(length)) if first.is_empty() => Range::Part(size.saturating_sub(length), size - 1),
        (Some(start), _) if start >= size => Range::Outside,
        (Some(start), None) if last.is_empty() => Range::Part(start, size - 1),
        (Some(start), Some(end)) if end >= start => Range::Part(start, end.min(size - 1)),
        _ => Range::All,
    }
}

/// The type of the pictures, videos and sounds that the page shows itself. The viewer tells the others by their content.
fn kind_of(path: &Path) -> &'static str {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranges() {
        assert_eq!(part("bytes=0-3", 10), Range::Part(0, 3));
        assert_eq!(part("bytes=4-", 10), Range::Part(4, 9));
        assert_eq!(part("bytes=4-99", 10), Range::Part(4, 9));
        assert_eq!(part("bytes=-3", 10), Range::Part(7, 9));
        assert_eq!(part("bytes=-30", 10), Range::Part(0, 9));
        assert_eq!(part("bytes=10-", 10), Range::Outside);
        assert_eq!(part("bytes=-0", 10), Range::Outside);
        assert_eq!(part("bytes=0-", 0), Range::Outside);
        assert_eq!(part("bytes=5-2", 10), Range::All);
        assert_eq!(part("bytes=0-1,4-5", 10), Range::All);
        assert_eq!(part("lines=1-2", 10), Range::All);
    }

    /// Asks as a browser does and gives the head and the body of the answer.
    async fn ask(address: &Address, method: &str, query: &str, headers: &str) -> (String, Vec<u8>) {
        use tokio::io::AsyncWriteExt;
        let host = address.base.strip_prefix("http://").unwrap();
        let mut stream = tokio::net::TcpStream::connect(host).await.unwrap();
        let host_line = if headers.contains("Host:") { String::new() } else { format!("Host: {host}\r\n") };
        stream.write_all(format!("{method} /a.txt?{query} HTTP/1.1\r\n{host_line}{headers}Connection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut all = Vec::new();
        stream.read_to_end(&mut all).await.unwrap();
        let end = all.windows(4).position(|four| four == b"\r\n\r\n").unwrap();
        (String::from_utf8_lossy(&all[..end]).to_lowercase(), all[end + 4..].to_vec())
    }

    #[cfg(windows)]
    #[test]
    fn what_is_only_in_the_cloud_is_not_fetched_for_a_picture() {
        tauri::async_runtime::block_on(async {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("a.txt");
            std::fs::write(&path, b"0123456789").unwrap();
            folders::mark_online(&path);
            let address = serve().await.unwrap();
            let name: String = path.to_str().unwrap().bytes().map(|byte| format!("%{byte:02X}")).collect();
            let query = format!("path={name}&signature={}", address.key);
            let (head, body) = ask(&address, "GET", &format!("{query}-here"), "").await;
            assert!(head.starts_with("http/1.1 409") && body.is_empty(), "{head}");
            // Whoever opens it gets it.
            assert!(ask(&address, "GET", &query, "").await.0.starts_with("http/1.1 200"));
        });
    }

    #[test]
    fn gives_files_only_to_the_page() {
        tauri::async_runtime::block_on(async {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("ä b.txt");
            std::fs::write(&path, b"0123456789").unwrap();
            let address = serve().await.unwrap();
            let name: String = path.to_str().unwrap().bytes().map(|byte| format!("%{byte:02X}")).collect();
            let query = format!("path={name}&signature={}", address.key);
            let page = "Origin: http://tauri.localhost\r\n";

            let (head, body) = ask(&address, "GET", &query, page).await;
            assert!(head.starts_with("http/1.1 200") && head.contains("access-control-allow-origin: http://tauri.localhost"), "{head}");
            assert_eq!(body, b"0123456789");
            let version = head.lines().find_map(|line| line.strip_prefix("etag: ")).unwrap().to_string();
            let (head, body) = ask(&address, "GET", &query, "Range: bytes=2-4\r\n").await;
            assert!(head.starts_with("http/1.1 206") && head.contains("content-range: bytes 2-4/10"), "{head}");
            assert_eq!(body, b"234");
            assert!(ask(&address, "GET", &query, &format!("If-None-Match: {version}\r\n")).await.0.starts_with("http/1.1 304"));
            let (head, body) = ask(&address, "HEAD", &query, "").await;
            assert!(head.contains("content-length: 10") && body.is_empty(), "{head}");
            assert!(ask(&address, "GET", &format!("{query}-here"), page).await.0.starts_with("http/1.1 200"));

            for (method, query, headers, status) in [
                ("GET", format!("path={name}&signature={}", "0".repeat(64)), page, 403),
                ("GET", format!("path={name}"), page, 403),
                ("GET", format!("path={name}&signature=-here"), page, 403),
                ("GET", query.clone(), "Origin: https://example.com\r\n", 403),
                ("GET", query.clone(), "Host: example.com\r\n", 403),
                ("POST", query.clone(), page, 405),
                ("GET", format!("path=a.txt&signature={}", address.key), page, 404),
                ("GET", format!("path={name}x&signature={}", address.key), page, 404),
            ] {
                let (head, body) = ask(&address, method, &query, headers).await;
                assert!(head.starts_with(&format!("http/1.1 {status}")), "{method} {query} {headers}: {head}");
                assert!(!body.windows(3).any(|three| three == b"012"));
            }
        });
    }
}
