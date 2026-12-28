//! Live preview: the page a task works on, inside RCode's window and running as it would in a browser.
//!
//! This is a second server on a port of its own. Every folder and every local server that is shown gets a
//! random name, and with it an origin of its own: `http://<name>.localhost:<port>`. So a page shown there
//! can neither read what belongs to another project nor use RCode's interface, and no website can guess
//! its address. Behind `http://<name>-8000.localhost:<port>` the page of a local server finds the server on
//! port 8000, which sees the same `Origin` as without the preview.
use crate::policy::{canon, resolve};
use crate::{msg, App};
use anyhow::{anyhow, bail, Context, Result};
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{header, uri::PathAndQuery, HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use futures_util::future::select_ok;
use futures_util::{stream, FutureExt, StreamExt};
use hyper_util::rt::TokioIo;
use percent_encoding::percent_decode_str;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::io::ReaderStream;

/// Runs inside every page that is shown: reports errors and lets the user point at something.
const SCRIPT: &str = include_str!("../ui/page.js");

/// What a preview shows.
#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    /// The files of a folder.
    Folder(PathBuf),
    /// A server on this computer, such as `localhost:5173`.
    Server(String),
}

/// Time and size of a file; nothing if there is none.
type Stamp = Option<(SystemTime, u64)>;

pub struct Site {
    source: Source,
    /// Files the page has asked for, as they were then.
    seen: Mutex<HashMap<PathBuf, Stamp>>,
    changed: AtomicBool,
}

#[derive(Default)]
pub struct Previews {
    port: OnceLock<u16>,
    sites: Mutex<HashMap<String, Arc<Site>>>,
}

impl Previews {
    pub fn port(&self) -> u16 {
        self.port.get().copied().unwrap_or(0)
    }

    /// The origin under which a source is shown. It stays the same while RCode runs.
    pub fn open(&self, source: Source) -> String {
        let mut sites = self.sites.lock().unwrap();
        let known = sites.iter().find(|(_, s)| s.source == source).map(|(name, _)| name.clone());
        let name = known.unwrap_or_else(|| {
            let name = uuid::Uuid::new_v4().simple().to_string();
            let site = Site { source, seen: Default::default(), changed: false.into() };
            sites.insert(name.clone(), Arc::new(site));
            name
        });
        self.origin(&name)
    }

    fn origin(&self, name: &str) -> String {
        format!("http://{name}.localhost:{}", self.port())
    }

    /// The site behind the start of an address or behind the value of a Host header.
    pub fn site(&self, address: &str) -> Option<(String, Arc<Site>)> {
        let host = address.strip_prefix("http://").unwrap_or(address).split('/').next()?;
        let name = host.strip_suffix(&format!(".localhost:{}", self.port()))?;
        Some((name.into(), self.sites.lock().unwrap().get(name)?.clone()))
    }

    /// An address as people and the model know it: files of a shown folder by their path in it.
    pub fn readable(&self, url: &str) -> String {
        let Some((name, site)) = self.site(url) else { return url.into() };
        let rest = &url[self.origin(&name).len()..];
        match &site.source {
            Source::Folder(_) => {
                let at = rest.find(['?', '#']).unwrap_or(rest.len());
                let (path, extra) = rest.split_at(at);
                let path = percent_decode_str(path.trim_start_matches('/')).decode_utf8_lossy().into_owned();
                (if path.is_empty() { "index.html".into() } else { path }) + extra
            }
            Source::Server(at) => format!("http://{at}{rest}"),
        }
    }
}

/// Starts the server. It costs next to nothing while nobody asks it for anything.
pub async fn start(app: &Arc<App>) -> Result<()> {
    for _ in 0..8 {
        let one = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = one.local_addr()?.port();
        // Browsers ask here first, and on Windows a refusal takes a second.
        let two = match TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => continue,
            other => other.ok(),
        };
        let _ = app.previews.port.set(port);
        for l in [Some(one), two].into_iter().flatten() {
            let router = Router::new().fallback(answer).with_state(app.clone());
            tokio::spawn(async move { axum::serve(l, router).await });
        }
        return Ok(());
    }
    bail!("no free port for the preview")
}

async fn answer(State(app): State<Arc<App>>, rq: Request) -> Response {
    let (parts, body) = rq.into_parts();
    let h = &parts.headers;
    let host = text(h, "host").to_string();
    // Another website could still embed files as pictures or scripts if it learned the name.
    if text(h, "sec-fetch-site") == "cross-site" && text(h, "sec-fetch-mode") == "no-cors" {
        return StatusCode::FORBIDDEN.into_response();
    }
    let r = if let Some((name, site)) = app.previews.site(&host) {
        match &site.source {
            Source::Folder(dir) => file(&app, &site, dir, &parts).await,
            Source::Server(at) => {
                let way = Way { own: app.previews.origin(&name), page: at, at };
                server(&app, &way, Request::from_parts(parts, body)).await
            }
        }
    } else if let Some((name, page, at)) = neighbour(&app, &host) {
        let way = Way { own: app.previews.origin(&name), page: &page, at: &at };
        server(&app, &way, Request::from_parts(parts, body)).await
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    r.unwrap_or_else(|e| plain(StatusCode::BAD_GATEWAY, &format!("{e:#}"), false))
}

/// `<name>-8000.localhost` is port 8000, asked by the page of the local server called `<name>`. Returns the
/// name, the address of the page and the address that is asked.
fn neighbour(app: &App, host: &str) -> Option<(String, String, String)> {
    let (name, rest) = host.split_once('-')?;
    let port: u16 = rest.split('.').next()?.parse().ok()?;
    let (name, site) = app.previews.site(&format!("{name}.{}", rest.split_once('.')?.1))?;
    let Source::Server(page) = &site.source else { return None };
    let at = format!("{}:{port}", page.split(':').next()?);
    local(app, &format!("http://{at}").parse().ok()?).ok()?;
    Some((name, page.clone(), at))
}

/// A page of RCode itself, for what cannot be shown.
fn plain(code: StatusCode, text: &str, again: bool) -> Response {
    let again = if again { "<meta http-equiv=refresh content=1>" } else { "" };
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let page = format!(
        "<!doctype html><meta charset=utf-8>{again}<style>:root{{color-scheme:light dark}}body{{display:grid;\
         place-items:center;min-height:90vh;font:14px system-ui;color:GrayText;text-align:center}}</style><p>{text}"
    );
    (code, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response()
}

fn text<'a>(h: &'a HeaderMap, name: &str) -> &'a str {
    h.get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
}

// ---------- files ----------

/// Files such as `.env` or `.git/config` are nobody else's business, not even that of a script in the
/// page. Inside `node_modules` a leading dot means nothing; pnpm keeps its packages in `.pnpm`.
fn hidden(p: &Path) -> bool {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .take_while(|n| n != "node_modules")
        .any(|n| n.starts_with('.'))
}

/// The path an address stands for, or nothing if it leads out of the folder.
fn locate(app: &App, dir: &Path, path: &str) -> Option<PathBuf> {
    // On Windows a backslash separates folders too, and a colon leads to other drives and hidden streams.
    if path.contains(['\\', ':', '\0']) || hidden(Path::new(path)) {
        return None;
    }
    let p = resolve(dir, path);
    let inside = p.strip_prefix(dir).is_ok_and(|rest| !hidden(rest)) && !p.starts_with(&app.dir);
    inside.then_some(p)
}

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    Some((m.modified().ok()?, m.len()))
}

impl Site {
    /// Remembers a file the page needs. Packages do not change while someone works on a page.
    fn saw(&self, p: &Path, now: Stamp) {
        if p.components().any(|c| c.as_os_str() == "node_modules") {
            return;
        }
        let mut seen = self.seen.lock().unwrap();
        if seen.len() < 400 && seen.insert(p.into(), now).is_some_and(|old| old != now) {
            // Someone else loaded the new version before the change was noticed.
            self.changed.store(true, Ordering::Relaxed);
        }
    }

    fn differs(&self) -> bool {
        let mut any = self.changed.swap(false, Ordering::Relaxed);
        for (p, old) in self.seen.lock().unwrap().iter_mut() {
            let now = stamp(p);
            any |= *old != now;
            *old = now;
        }
        any
    }

    /// Waits until a file the page uses has changed. Gives up after a while, so that no request stays open
    /// for ever.
    pub async fn change(&self) -> bool {
        for _ in 0..60 {
            if self.differs() {
                // Several files are often written one after the other.
                for _ in 0..10 {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    if !self.differs() {
                        break;
                    }
                }
                self.seen.lock().unwrap().clear();
                return true;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        false
    }
}

/// Endings and content types. Everything else is sent as bytes.
const KINDS: &[(&str, &str)] = &[
    ("html htm", "text/html; charset=utf-8"),
    ("js mjs cjs", "text/javascript; charset=utf-8"),
    ("css", "text/css; charset=utf-8"),
    ("json map webmanifest", "application/json"),
    ("txt md csv glsl vert frag wgsl obj mtl", "text/plain; charset=utf-8"),
    ("xml", "application/xml"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("jpg jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("ico", "image/x-icon"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg oga", "audio/ogg"),
    ("m4a", "audio/mp4"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("wasm", "application/wasm"),
    ("gltf", "model/gltf+json"),
    ("glb", "model/gltf-binary"),
    ("pdf", "application/pdf"),
];

pub fn kind(p: &Path) -> &'static str {
    let end = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let known = KINDS.iter().find(|(ends, _)| ends.split(' ').any(|e| e == end));
    known.map_or("application/octet-stream", |(_, kind)| kind)
}

/// Where a page that was made for the root of a server finds its files: `/style.css` asked for by
/// `site/index.html` is `site/style.css`.
fn beside(app: &App, dir: &Path, path: &str, referer: &str) -> Option<String> {
    let from = referer.parse::<Uri>().ok()?;
    let from = percent_decode_str(from.path()).decode_utf8().ok()?.into_owned();
    let mut folder = Path::new(from.trim_start_matches('/')).parent()?;
    while !folder.as_os_str().is_empty() {
        let near = format!("{}/{path}", folder.to_string_lossy().replace('\\', "/"));
        if locate(app, dir, &near).is_some_and(|p| p.is_file()) {
            return Some(near);
        }
        folder = folder.parent()?;
    }
    None
}

fn to(path: &str, query: Option<&str>) -> Response {
    let query = query.map(|q| format!("?{q}")).unwrap_or_default();
    let path = percent_encoding::utf8_percent_encode(path, PATH);
    let to = HeaderValue::from_str(&format!("/{path}{query}"));
    let to = to.unwrap_or(HeaderValue::from_static("/"));
    (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, to)]).into_response()
}

/// Characters that have a meaning in an address and may be part of a file name.
const PATH: &percent_encoding::AsciiSet =
    &percent_encoding::CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'<').add(b'>').add(b'?');

async fn file(app: &App, site: &Site, dir: &Path, rq: &Parts) -> Result<Response> {
    if !matches!(rq.method, Method::GET | Method::HEAD) {
        return Ok(StatusCode::METHOD_NOT_ALLOWED.into_response());
    }
    let (h, query) = (&rq.headers, rq.uri.query());
    let path = percent_decode_str(rq.uri.path()).decode_utf8()?.into_owned();
    let path = path.trim_start_matches('/');
    let missing = || {
        let text = msg!("Bu dosya yok: {path}", "There is no such file: {path}");
        plain(StatusCode::NOT_FOUND, &text, false)
    };
    let Some(mut p) = locate(app, dir, path) else { return Ok(missing()) };
    if p.is_dir() {
        if !path.is_empty() && !path.ends_with('/') {
            return Ok(to(&format!("{path}/"), query));
        }
        p = p.join("index.html");
    }
    let now = stamp(&p);
    let Some((_, size)) = now else {
        if let Some(near) = beside(app, dir, path, text(h, "referer")) {
            return Ok(to(&near, query));
        }
        // The page loads again as soon as the file is there.
        site.saw(&p, None);
        return Ok(missing());
    };
    site.saw(&p, now);
    let kind = kind(&p);
    if kind.starts_with("text/html") && size < 20_000_000 {
        let mut r = Response::new(Body::empty());
        let out = r.headers_mut();
        out.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        out.insert(header::CONTENT_SECURITY_POLICY, frame(app)?);
        *r.body_mut() = with_script(Body::from(tokio::fs::read(&p).await?), &script(app, "", "")).await;
        return Ok(r);
    }
    send(&p, kind, h, rq.method == Method::GET).await
}

/// A file as it is, or the part of it that was asked for.
pub async fn send(p: &Path, kind: &'static str, h: &HeaderMap, body: bool) -> Result<Response> {
    let Some((time, size)) = stamp(p) else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let mut r = Response::new(Body::empty());
    let out = r.headers_mut();
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    // Ask every time: the next version may be a second away.
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    let nanos = time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let tag = format!("\"{nanos:x}-{size:x}\"");
    out.insert(header::ETAG, HeaderValue::from_str(&tag)?);
    if text(h, "if-none-match") == tag {
        *r.status_mut() = StatusCode::NOT_MODIFIED;
        return Ok(r);
    }
    // Without this, sound and video can only be played from the start.
    out.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let (mut from, mut length) = (0, size);
    if let Some((a, b)) = range(text(h, "range"), size) {
        (from, length) = (a, b - a + 1);
        out.insert(header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes {a}-{b}/{size}"))?);
        *r.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    r.headers_mut().insert(header::CONTENT_LENGTH, length.into());
    if body {
        let mut f = tokio::fs::File::open(p).await?;
        f.seek(std::io::SeekFrom::Start(from)).await?;
        *r.body_mut() = Body::from_stream(ReaderStream::with_capacity(f.take(length), 64 << 10));
    }
    Ok(r)
}

/// First and last byte of a request for a part of a file.
fn range(h: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = h.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (a, b) = match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => (a, b.min(last)),
        (Ok(a), Err(_)) if b.is_empty() => (a, last),
        (Err(_), Ok(n)) if a.is_empty() && n > 0 => (size.saturating_sub(n), last),
        _ => return None,
    };
    (a <= b).then_some((a, b))
}

// ---------- the script ----------

/// The script as an element. `server` is the address of the page if a local server delivers it.
fn script(app: &App, nonce: &str, server: &str) -> String {
    let nonce = if nonce.is_empty() { String::new() } else { format!(" nonce=\"{nonce}\"") };
    let code = SCRIPT.replace("__PORT__", &app.port.to_string()).replace("__SERVER__", server);
    format!("<script{nonce}>{code}</script>")
}

/// Only RCode's window may show the page in a frame, and the page itself.
fn frame(app: &App) -> Result<HeaderValue> {
    let p = app.port;
    let v = format!("frame-ancestors 'self' http://127.0.0.1:{p} http://localhost:{p}");
    Ok(HeaderValue::from_str(&v)?)
}

/// Where the script goes: right after `<head>`, so that it sees the first error too.
fn place(html: &[u8]) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let at = lower.windows(6).position(|w| w.starts_with(b"<head") && !w[5].is_ascii_alphanumeric())?;
    Some(at + lower[at..].iter().position(|b| *b == b'>')? + 1)
}

/// Pages may leave `<head>` out. Then the script goes behind the document type.
fn front(html: &[u8]) -> usize {
    let lower = html.to_ascii_lowercase();
    let kind = lower.windows(9).position(|w| w == b"<!doctype");
    kind.and_then(|at| Some(at + lower[at..].iter().position(|b| *b == b'>')? + 1)).unwrap_or(0)
}

/// Adds the script to a page without waiting for the end of it.
async fn with_script(body: Body, script: &str) -> Body {
    let mut rest = body.into_data_stream();
    let mut start = Vec::new();
    while start.len() < 4096 && place(&start).is_none() {
        let Some(Ok(b)) = rest.next().await else { break };
        start.extend_from_slice(&b);
    }
    let at = place(&start).unwrap_or_else(|| front(&start));
    start.splice(at..at, script.bytes());
    Body::from_stream(stream::iter([Ok(Bytes::from(start))]).chain(rest))
}

// ---------- servers ----------

/// Host and port of a server on this computer. Anything else, and RCode itself, is refused.
pub fn local(app: &App, url: &Uri) -> Result<String> {
    let host = url.host().unwrap_or("").to_lowercase();
    if !matches!(host.as_str(), "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]" | "[::]") {
        bail!(msg!(
            "Burada yalnızca bu bilgisayardaki sayfalar gösterilir",
            "Only pages of this computer can be shown here"
        ));
    }
    if url.scheme_str() == Some("https") {
        bail!(msg!(
            "Bu sunucu https kullanıyor. Onu kendi tarayıcında aç.",
            "This server uses https. Open it in your own browser."
        ));
    }
    let port = url.port_u16().unwrap_or(80);
    if port == app.port || port == app.previews.port() {
        bail!(msg!("Bu, RCode'un kendi adresi", "This is RCode's own address"));
    }
    let host = if host == "127.0.0.1" { host } else { "localhost".into() };
    Ok(format!("{host}:{port}"))
}

/// Connects to a local server. `localhost` stands for two addresses and most servers listen on one of
/// them, so both are tried at once.
async fn connect(at: &str) -> std::io::Result<TcpStream> {
    let (host, port) = at.rsplit_once(':').unwrap_or((at, "80"));
    let port = port.parse().unwrap_or(80);
    let one = |ip: IpAddr| TcpStream::connect((ip, port)).boxed();
    let mut all = vec![one(Ipv4Addr::LOCALHOST.into())];
    if host == "localhost" {
        all.push(one(Ipv6Addr::LOCALHOST.into()));
    }
    Ok(select_ok(all).await?.0)
}

/// Passes a request on, and joins both connections if they change to another protocol, as WebSockets do.
async fn pass(to: TcpStream, mut rq: Request) -> Result<Response> {
    let (mut to, conn) = hyper::client::conn::http1::handshake(TokioIo::new(to)).await?;
    tokio::spawn(conn.with_upgrades());
    let mine = hyper::upgrade::on(&mut rq);
    let mut r = to.send_request(rq).await?;
    if r.status() == StatusCode::SWITCHING_PROTOCOLS {
        let theirs = hyper::upgrade::on(&mut r);
        tokio::spawn(async move {
            if let (Ok(a), Ok(b)) = tokio::join!(mine, theirs) {
                let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(a), &mut TokioIo::new(b)).await;
            }
        });
    }
    Ok(r.map(Body::new))
}

/// What is found at the address of a local server.
#[derive(PartialEq, Debug)]
pub enum Found {
    /// Nothing yet.
    Nobody,
    Page,
    /// Something else, such as a database or an API.
    Other,
}

pub async fn probe(url: &str) -> Found {
    let ask = async {
        let url: Uri = url.parse()?;
        let at = url.authority().ok_or_else(|| anyhow!("no host"))?.to_string();
        let Ok(to) = connect(&at).await else { return Ok(Found::Nobody) };
        let path = url.path_and_query().map_or("/", PathAndQuery::as_str);
        let rq = Request::get(path).header(header::HOST, at).header(header::ACCEPT, "text/html");
        let r = pass(to, rq.body(Body::empty())?).await?;
        let page = text(r.headers(), "content-type").starts_with("text/html") || r.status().is_redirection();
        anyhow::Ok(if page { Found::Page } else { Found::Other })
    };
    match tokio::time::timeout(Duration::from_secs(20), ask).await {
        Ok(r) => r.unwrap_or(Found::Other),
        // Some build the page only when it is asked for, and that takes a while.
        Err(_) => Found::Page,
    }
}

/// The way of a request: the origin the browser knows, the address of the page behind it, and the server
/// that is asked. That is the server of the page, unless the page asks one on another port.
struct Way<'a> {
    own: String,
    page: &'a str,
    at: &'a str,
}

impl Way<'_> {
    /// Adds the names that local servers have here to the addresses in a page's policy.
    fn names(&self, policy: &str) -> String {
        static R: OnceLock<regex::Regex> = OnceLock::new();
        let r = R.get_or_init(|| {
            regex::Regex::new(r"\b(http|ws)://(?:localhost|127\.0\.0\.1):(\d+|\*)").expect("regex")
        });
        let (name, end) = self.own["http://".len()..].split_once('.').unwrap_or_default();
        let here = |c: &regex::Captures| {
            let host = match &c[2] {
                "*" => "*".into(),
                port if self.page.ends_with(&format!(":{port}")) => name.to_string(),
                port => format!("{name}-{port}"),
            };
            format!("{} {}://{host}.{end}", &c[0], &c[1])
        };
        r.replace_all(policy, here).into_owned()
    }
}

/// Replaces the start of a header's value.
fn swap(h: &mut HeaderMap, name: HeaderName, from: &str, to: &str) -> Result<()> {
    if let Some(rest) = h.get(&name).and_then(|v| v.to_str().ok()?.strip_prefix(from)) {
        let v = HeaderValue::from_str(&format!("{to}{rest}"))?;
        h.insert(name, v);
    }
    Ok(())
}

/// Shows a page of a local server. The server sees a normal request to itself; its answer is changed
/// only as far as the frame and the script need it.
async fn server(app: &App, way: &Way<'_>, mut rq: Request) -> Result<Response> {
    let (own, at, page) = (way.own.as_str(), way.at, format!("http://{}", way.page));
    let whole = rq.uri().path_and_query().map_or("/", PathAndQuery::as_str).to_string();
    let visit = text(rq.headers(), "sec-fetch-mode") == "navigate";
    *rq.uri_mut() = whole.parse()?;
    let h = rq.headers_mut();
    h.insert(header::HOST, HeaderValue::from_str(at)?);
    // The answer must be readable, and nothing is gained by packing it for a way inside the computer.
    h.remove(header::ACCEPT_ENCODING);
    if visit {
        // A page from the cache would carry the script of an earlier visit.
        h.remove(header::IF_NONE_MATCH);
        h.remove(header::IF_MODIFIED_SINCE);
        h.insert("sec-fetch-dest", HeaderValue::from_static("document"));
    }
    if text(h, "sec-fetch-site") == "cross-site" {
        h.insert("sec-fetch-site", HeaderValue::from_static(if visit { "none" } else { "same-site" }));
    }
    swap(h, header::ORIGIN, own, &page)?;
    swap(h, header::REFERER, own, &page)?;
    let r = match connect(at).await {
        Ok(to) => pass(to, rq).await.with_context(|| at.to_string())?,
        Err(_) if visit => {
            let text = msg!("{at} henüz yanıt vermiyor", "{at} does not answer yet");
            return Ok(plain(StatusCode::BAD_GATEWAY, &text, true));
        }
        Err(e) => bail!("{at}: {e}"),
    };
    let (mut parts, body) = r.into_parts();
    let h = &mut parts.headers;
    let html = visit && text(h, "content-type").starts_with("text/html");
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let all = |h: &mut HeaderMap, name: HeaderName, change: &dyn Fn(&str) -> String| -> Result<()> {
        let old: Vec<_> = h.get_all(&name).iter().cloned().collect();
        h.remove(&name);
        for v in old.iter().filter_map(|v| v.to_str().ok()).map(change).filter(|v| !v.is_empty()) {
            h.append(&name, HeaderValue::from_str(&v)?);
        }
        Ok(())
    };
    all(h, header::CONTENT_SECURITY_POLICY, &|p| loosen(&way.names(p), &nonce))?;
    all(h, header::SET_COOKIE, &cookie)?;
    h.remove(header::X_FRAME_OPTIONS);
    // Redirects stay in the preview, and permission given to the page's own address is meant for this one.
    swap(h, header::LOCATION, &page, own)?;
    swap(h, header::ACCESS_CONTROL_ALLOW_ORIGIN, &page, own)?;
    if !html || h.contains_key(header::CONTENT_ENCODING) {
        return Ok(Response::from_parts(parts, body));
    }
    for k in [header::CONTENT_LENGTH, header::ETAG, header::LAST_MODIFIED] {
        h.remove(k);
    }
    h.append(header::CONTENT_SECURITY_POLICY, frame(app)?);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let body = with_script(body, &script(app, &nonce, way.page)).await;
    Ok(Response::from_parts(parts, body))
}

/// Lets RCode show the page in a frame and add its script. The rest of the page's own policy stays, so
/// that what it forbids fails here too.
fn loosen(policy: &str, nonce: &str) -> String {
    let mut parts: Vec<String> = policy.split(';').map(|p| p.trim().to_string()).collect();
    let name = |p: &str| p.split_whitespace().next().unwrap_or("").to_lowercase();
    parts.retain(|p| {
        !matches!(name(p).as_str(), "" | "frame-ancestors" | "sandbox" | "upgrade-insecure-requests")
    });
    // The first of these that exists decides about scripts in the page.
    let ruling = ["script-src-elem", "script-src", "default-src"];
    if let Some(p) = ruling.iter().find_map(|r| parts.iter().position(|p| name(p) == *r)) {
        let strict = parts[p].contains("'nonce-") || parts[p].contains("'sha");
        // Next to a nonce, 'unsafe-inline' would lose its meaning for the page's own scripts.
        if strict || !parts[p].contains("'unsafe-inline'") {
            parts[p] = parts[p].replace("'none'", "") + &format!(" 'nonce-{nonce}'");
        }
    }
    parts.join("; ")
}

/// In a frame, browsers keep only cookies that say they are meant for it.
fn cookie(c: &str) -> String {
    let drop = ["samesite", "secure", "domain", "partitioned"];
    let keep = |p: &&str| !drop.contains(&p.split('=').next().unwrap_or("").trim().to_lowercase().as_str());
    let mut parts = c.split(';');
    let value = parts.next().unwrap_or("");
    let rest: String = parts.filter(keep).map(|p| format!(";{p}")).collect();
    format!("{value}{rest}; SameSite=None; Secure; Partitioned")
}

/// The address under which a file of a folder is shown. `extra` is what follows the path, such as `#top`.
/// Nothing if the file may not be shown.
pub fn page(app: &App, ws: &Path, file: &Path, extra: &str) -> Option<String> {
    app.previews.port.get()?;
    let dir = canon(ws).ok()?;
    let rel = canon(file).ok()?.strip_prefix(&dir).ok()?.to_string_lossy().replace('\\', "/");
    locate(app, &dir, &rel)?;
    let path = percent_encoding::utf8_percent_encode(&rel, PATH);
    Some(format!("{}/{path}{extra}", app.previews.open(Source::Folder(dir))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use axum::extract::ws::WebSocketUpgrade;
    use axum::routing::{any, get};

    /// An app with its preview, and a folder with files.
    async fn stage(files: &[(&str, &str)]) -> (tempfile::TempDir, Arc<App>, PathBuf) {
        let keep = tempfile::tempdir().unwrap();
        let root = canon(keep.path()).unwrap();
        for (name, text) in files.iter().chain([&("home/config.json", "{}")]) {
            let p = root.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let app = App::new(root.join("home"), Config::default(), reqwest::Client::new(), "t".into(), 4);
        let app = Arc::new(app);
        start(&app).await.unwrap();
        (keep, app, root.join("ws"))
    }

    struct Answer(u16, HeaderMap, String);

    impl Answer {
        fn header(&self, name: &str) -> &str {
            text(&self.1, name)
        }
    }

    /// Asks as a browser would. `headers` are pairs in one line: `range: bytes=0-1`.
    async fn ask(app: &App, url: &str, headers: &[&str]) -> Answer {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let mut rq = Request::builder().uri(if path.is_empty() { "/" } else { path });
        if !headers.iter().any(|h| h.starts_with("host:")) {
            rq = rq.header("host", host);
        }
        for h in headers {
            let (name, value) = h.split_once(": ").unwrap();
            rq = rq.header(name, value);
        }
        let to = connect(&format!("127.0.0.1:{}", app.previews.port())).await.unwrap();
        let (parts, body) = pass(to, rq.body(Body::empty()).unwrap()).await.unwrap().into_parts();
        let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
        Answer(parts.status.as_u16(), parts.headers, String::from_utf8_lossy(&body).into())
    }

    /// Starts a server and returns its address.
    async fn serve(router: Router) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("localhost:{}", l.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(l, router).await });
        at
    }

    #[tokio::test]
    async fn shows_a_folder_and_nothing_else() {
        let (_keep, app, ws) = stage(&[
            ("ws/index.html", "<!doctype html><html><HEAD lang=x><title>a</title>"),
            ("ws/iki söz.txt", "ü"),
            ("ws/.env", "KEY"),
            ("ws/a/.git/config", "KEY"),
            ("ws/node_modules/.pnpm/x.js", "x"),
            ("ws/site/index.html", "<p>"),
            ("ws/site/style.css", "p {}"),
            ("beside.txt", "KEY"),
        ])
        .await;
        let own = app.previews.open(Source::Folder(ws.clone()));
        assert_eq!(app.previews.open(Source::Folder(ws.clone())), own, "one name for one folder");
        let get = |path: &str| {
            let url = format!("{own}{path}");
            let app = app.clone();
            async move { ask(&app, &url, &[]).await }
        };
        let page = get("/").await;
        assert!(page.2.starts_with("<!doctype html><html><HEAD lang=x><script>"), "{}", &page.2[..80]);
        assert!(page.2.ends_with("</script><title>a</title>") && !page.2.contains("__PORT__"));
        assert!(page.header("content-security-policy").contains("http://127.0.0.1:4"));
        assert_eq!(get("/iki%20s%C3%B6z.txt").await.2, "ü");
        assert_eq!(get("/node_modules/.pnpm/x.js").await.2, "x");
        for path in [
            "/.env",
            "/%2eenv",
            "/a/.git/config",
            "/../beside.txt",
            "/..%2fbeside.txt",
            "/a/../../beside.txt",
        ] {
            let r = get(path).await;
            assert!(r.0 == 404 && !r.2.contains("KEY"), "{path}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(ws.join("../beside.txt"), ws.join("link.txt")).unwrap();
            assert_eq!(get("/link.txt").await.0, 404);
        }
        // A folder gets its slash, and a page made for the root of a server its files.
        assert_eq!(get("/site").await.header("location"), "/site/");
        let from = format!("referer: {own}/site/index.html");
        assert_eq!(
            ask(&app, &format!("{own}/style.css"), &[&from]).await.header("location"),
            "/site/style.css"
        );
        // Other names lead nowhere, and other websites may not even embed something.
        for host in ["127.0.0.1", "localhost", "x.localhost"] {
            let host = format!("host: {host}:{}", app.previews.port());
            assert_eq!(ask(&app, &own, &[&host]).await.0, 404, "{host}");
        }
        let foreign = ["sec-fetch-site: cross-site", "sec-fetch-mode: no-cors"];
        assert_eq!(ask(&app, &own, &foreign).await.0, 403);
        // Sound and video are fetched in parts, and unchanged files not at all.
        let part = ask(&app, &format!("{own}/site/style.css"), &["range: bytes=2-"]).await;
        assert_eq!((part.0, part.2.as_str(), part.header("content-range")), (206, "{}", "bytes 2-3/4"));
        let same = format!("if-none-match: {}", part.header("etag"));
        assert_eq!(ask(&app, &format!("{own}/site/style.css"), &[&same]).await.0, 304);
        assert_eq!(app.previews.readable(&format!("{own}/iki%20s%C3%B6z.txt?a#b")), "iki söz.txt?a#b");
        // The page loads again when something it uses changes or appears.
        let (_, site) = app.previews.site(&own).unwrap();
        site.change().now_or_never();
        assert_eq!(get("/later.js").await.0, 404);
        let change = tokio::time::timeout(Duration::from_secs(9), site.change());
        let write = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            std::fs::write(ws.join("later.js"), "1").unwrap();
        };
        assert_eq!(tokio::join!(change, write).0, Ok(true));
    }

    #[tokio::test]
    async fn shows_a_server_as_it_is() {
        let (_keep, app, _) = stage(&[]).await;
        let echo = |h: HeaderMap, body: String| async move {
            let all = ["host", "origin", "referer", "sec-fetch-site", "sec-fetch-dest"]
                .map(|k| text(&h, k).to_string());
            let own = format!("http://{}", all[0]);
            let head = [
                ("content-type", "text/html".to_string()),
                ("x-frame-options", "DENY".into()),
                ("set-cookie", "a=1; Path=/; SameSite=Lax".into()),
                ("content-security-policy", "script-src 'self'; frame-ancestors 'none'".into()),
                ("location", format!("{own}/next")),
            ];
            (head, format!("<head>{} {body}", all.join(" ")))
        };
        let live = |ws: WebSocketUpgrade, h: HeaderMap| async move {
            let origin = text(&h, "origin").to_string();
            ws.on_upgrade(|mut s| async move {
                let _ = s.send(axum::extract::ws::Message::Text(origin)).await;
            })
        };
        let at = serve(Router::new().route("/", any(echo)).route("/live", get(live))).await;
        let own = app.previews.open(Source::Server(at.clone()));
        let from = [format!("origin: {own}"), format!("referer: {own}/a")];
        let visit = [
            &from[0],
            &from[1],
            "sec-fetch-mode: navigate",
            "sec-fetch-site: cross-site",
            "sec-fetch-dest: iframe",
        ];
        let r = ask(&app, &own, &visit.map(|h| h as &str)).await;
        let nonce = r.2.split('"').nth(1).unwrap();
        assert!(r.2.ends_with(&format!("{at} http://{at} http://{at}/a none document ")), "{}", r.2);
        let rules: Vec<_> =
            r.1.get_all("content-security-policy").iter().map(|v| v.to_str().unwrap()).collect();
        assert_eq!(rules[0], format!("script-src 'self' 'nonce-{nonce}'"));
        assert!(rules[1].starts_with("frame-ancestors 'self'") && r.header("x-frame-options").is_empty());
        assert_eq!(r.header("set-cookie"), "a=1; Path=/; SameSite=None; Secure; Partitioned");
        assert_eq!(r.header("location"), format!("{own}/next"));
        // What is not a visit arrives as it was sent.
        assert!(ask(&app, &own, &[]).await.2.starts_with("<head>localhost"));

        // Another local server lets this page in, because it hears the address it knows.
        let other = serve(Router::new().route("/", any(echo)).route("/live", get(live))).await;
        let port = other.split_once(':').unwrap().1;
        let there = own.replacen('.', &format!("-{port}."), 1);
        let r = ask(&app, &there, &[&from[0], "sec-fetch-site: cross-site", "sec-fetch-mode: cors"]).await;
        assert_eq!(r.2, format!("<head>{other} http://{at}  same-site  "));
        let ws = there.replacen("http", "ws", 1) + "/live";
        let rq = Request::builder()
            .uri(&ws)
            .header("host", ws[5..].split('/').next().unwrap())
            .header("origin", &own)
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==");
        let to = connect(&format!("127.0.0.1:{}", app.previews.port())).await.unwrap();
        let (mut live, _) = tokio_tungstenite::client_async(rq.body(()).unwrap(), to).await.unwrap();
        assert_eq!(live.next().await.unwrap().unwrap().into_text().unwrap(), format!("http://{at}"));

        assert_eq!(probe(&format!("http://{at}")).await, Found::Page);
        assert_eq!(probe(&format!("http://{at}/none")).await, Found::Other);
        assert_eq!(probe("http://127.0.0.1:1/").await, Found::Nobody);
        for url in
            ["http://example.com", "http://192.168.1.1:80", "https://localhost:1", "http://localhost:4"]
        {
            assert!(local(&app, &url.parse().unwrap()).is_err(), "{url}");
        }
        assert_eq!(local(&app, &"http://0.0.0.0:80/a".parse().unwrap()).unwrap(), "localhost:80");
    }

    #[test]
    fn policies_let_the_script_in() {
        for (policy, want) in [
            ("default-src 'none'; img-src *", "default-src  'nonce-n'; img-src *"),
            ("script-src 'unsafe-inline'; sandbox", "script-src 'unsafe-inline'"),
            ("script-src 'nonce-a' 'unsafe-inline'", "script-src 'nonce-a' 'unsafe-inline' 'nonce-n'"),
            (
                "default-src 'self'; script-src-elem 'self'",
                "default-src 'self'; script-src-elem 'self' 'nonce-n'",
            ),
            ("img-src *; upgrade-insecure-requests;", "img-src *"),
        ] {
            assert_eq!(loosen(policy, "n"), want, "{policy}");
        }
        let way = Way { own: "http://a.localhost:9".into(), page: "localhost:5173", at: "" };
        assert_eq!(
            way.names("connect-src 'self' ws://localhost:5173 http://127.0.0.1:8000/api http://localhost:*"),
            "connect-src 'self' ws://localhost:5173 ws://a.localhost:9 http://127.0.0.1:8000 \
             http://a-8000.localhost:9/api http://localhost:* http://*.localhost:9"
        );
    }

    #[test]
    fn the_script_comes_first() {
        for (html, want) in [
            ("<html><header></header><head a='b'>x", "<html><header></header><head a='b'>|x"),
            ("<!-- x --><!DOCTYPE html>\n<p>", "<!-- x --><!DOCTYPE html>|\n<p>"),
            ("<p>", "|<p>"),
        ] {
            let at = place(html.as_bytes()).unwrap_or_else(|| front(html.as_bytes()));
            assert_eq!(format!("{}|{}", &html[..at], &html[at..]), want);
        }
    }

    #[test]
    fn parts_of_files() {
        for (h, want) in [
            ("bytes=0-", Some((0, 9))),
            ("bytes=2-4", Some((2, 4))),
            ("bytes=-3", Some((7, 9))),
            ("bytes=5-99", Some((5, 9))),
            ("bytes=10-", None),
            ("bytes=4-2", None),
            ("", None),
        ] {
            assert_eq!(range(h, 10), want, "{h}");
        }
        assert_eq!(range("bytes=0-", 0), None);
    }
}
