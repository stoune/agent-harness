//! Serves the read-only board on a loopback address.
//!
//! The page and its scripts are static and hold no project data. The data
//! routes need the key of this run, which the user gets in the printed link.

use super::snapshot::{self, CardView, Snapshot};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const INDEX_HTML: &str = include_str!("assets/index.html");
const BOARD_CSS: &str = include_str!("assets/board.css");
const BOARD_JS: &str = include_str!("assets/board.js");
const VIEW_JS: &str = include_str!("assets/view.js");

const MAX_HEAD: usize = 8 * 1024;
const HEAD_DEADLINE: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 32;
const MAX_CARD: u64 = 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(3);

const SECURITY_HEADERS: &str = "Cache-Control: no-store\r\n\
X-Content-Type-Options: nosniff\r\n\
Referrer-Policy: no-referrer\r\n\
Cross-Origin-Resource-Policy: same-origin\r\n\
X-Frame-Options: DENY\r\n\
Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; \
connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; \
frame-ancestors 'none'\r\n";

pub struct Options {
    /// 0 lets the operating system pick a free port.
    pub port: u16,
    pub open: bool,
}

/// Serves the board until the process is stopped.
pub fn run(repo_root: &Path, options: &Options) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port))
        .map_err(|error| format!("cannot listen on 127.0.0.1:{}: {error}", options.port))?;
    let port = listener
        .local_addr()
        .map_err(|error| format!("cannot read the listening address: {error}"))?
        .port();
    let key = new_key()?;

    // The first snapshot comes before the link, so that setup errors exit here.
    let first = snapshot::build(repo_root)?;
    let root = repo_root.to_path_buf();
    let cache = Cache::new(first, MAX_AGE, move || {
        snapshot::build(&root).map_err(|error| public_error(&root, &error))
    });
    let board = Arc::new(Board::new(port, key, cache));

    let url = format!("http://127.0.0.1:{port}/#key={}", board.key);
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "Board: {url}\nPress Ctrl+C to stop.")
        .and_then(|()| stdout.flush())
        .map_err(|error| format!("cannot print the board link: {error}"))?;
    drop(stdout);
    if options.open {
        open_browser(&url);
    }
    accept(&listener, &board);
    Ok(())
}

fn new_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("cannot create a key: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn open_browser(url: &str) {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let spawned = Command::new(program)
        .args(args)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    const WARNING: &str = "WARNING: cannot open the browser; open the link yourself";
    match spawned {
        Ok(mut child) => {
            thread::spawn(move || {
                if !child.wait().is_ok_and(|status| status.success()) {
                    eprintln!("{WARNING}.");
                }
            });
        }
        Err(error) => eprintln!("{WARNING}: {error}"),
    }
}

/// An error text for the page. Anything that still looks like an absolute path
/// after redaction is replaced as a whole.
fn public_error(root: &Path, error: &str) -> String {
    let text = snapshot::redact_text(root, error);
    if has_absolute_path(&text) {
        "cannot read the board data; see `agent-ctl board snapshot --json`".to_string()
    } else {
        text
    }
}

fn has_absolute_path(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len()).any(|i| {
        let before = i.checked_sub(1).map(|j| chars[j]);
        let at = |offset: usize| chars.get(i + offset).copied();
        let starts_token =
            before.is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | '='));
        let drive = chars[i].is_ascii_alphabetic()
            && !before.is_some_and(char::is_alphanumeric)
            && at(1) == Some(':')
            && matches!(at(2), Some('\\' | '/'));
        let rooted = starts_token
            && matches!(chars[i], '/' | '\\')
            && at(1).is_some_and(|c| c.is_alphanumeric() || matches!(c, '\\' | '.' | '_'));
        drive || rooted
    })
}

// ---------------------------------------------------------------- cache

/// The last good value, refreshed in the background only when somebody asks.
struct Cache<T> {
    build: Box<dyn Fn() -> Result<T, String> + Send + Sync>,
    max_age: Duration,
    state: Mutex<State<T>>,
}

struct State<T> {
    value: Arc<T>,
    built: Instant,
    /// End of the last build, successful or not.
    attempted: Instant,
    refreshing: bool,
    error: Option<String>,
}

struct Cached<T> {
    value: Arc<T>,
    age: Duration,
    refreshing: bool,
    error: Option<String>,
}

impl<T: Send + Sync + 'static> Cache<T> {
    fn new(
        first: T,
        max_age: Duration,
        build: impl Fn() -> Result<T, String> + Send + Sync + 'static,
    ) -> Arc<Self> {
        let now = Instant::now();
        Arc::new(Self {
            build: Box::new(build),
            max_age,
            state: Mutex::new(State {
                value: Arc::new(first),
                built: now,
                attempted: now,
                refreshing: false,
                error: None,
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn peek(&self) -> Arc<T> {
        Arc::clone(&self.state().value)
    }

    /// Returns at once. Starts one background build if the value is old.
    fn get(self: &Arc<Self>) -> Cached<T> {
        let mut state = self.state();
        if !state.refreshing
            && state.built.elapsed() >= self.max_age
            && state.attempted.elapsed() >= self.max_age
        {
            let cache = Arc::clone(self);
            // The new thread waits for this lock before it stores its result.
            match thread::Builder::new().spawn(move || cache.refresh()) {
                Ok(_) => state.refreshing = true,
                Err(error) => state.error = Some(format!("cannot start a refresh: {error}")),
            }
        }
        Cached {
            value: Arc::clone(&state.value),
            age: state.built.elapsed(),
            refreshing: state.refreshing,
            error: state.error.clone(),
        }
    }

    fn refresh(&self) {
        let result = catch_unwind(AssertUnwindSafe(|| (self.build)()))
            .unwrap_or_else(|_| Err("the board could not be rebuilt: internal error".to_string()));
        let mut state = self.state();
        state.refreshing = false;
        state.attempted = Instant::now();
        match result {
            Ok(value) => {
                state.value = Arc::new(value);
                state.built = state.attempted;
                state.error = None;
            }
            Err(error) => state.error = Some(error),
        }
    }
}

// ---------------------------------------------------------------- request

#[derive(Debug, PartialEq, Eq)]
enum HeadError {
    /// The client closed or stayed silent without sending anything.
    Empty,
    Malformed,
    TooLarge,
}

#[derive(Debug)]
struct Request {
    method: String,
    /// Target without the query string.
    path: String,
    headers: Vec<(String, String)>,
}

impl Request {
    fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.headers
            .iter()
            .filter(move |(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Reads up to the empty line that ends the head. `read` must give up at the
/// overall deadline, so that a slow drip cannot hold the thread.
fn read_head(mut read: impl FnMut(&mut [u8]) -> io::Result<usize>) -> Result<Vec<u8>, HeadError> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let count = match read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let searched = head.len().saturating_sub(3);
        head.extend_from_slice(&chunk[..count]);
        if let Some(at) = head[searched..].windows(4).position(|w| w == b"\r\n\r\n") {
            let end = searched + at + 4;
            if end > MAX_HEAD {
                return Err(HeadError::TooLarge);
            }
            head.truncate(end);
            return Ok(head);
        }
        if head.len() >= MAX_HEAD {
            return Err(HeadError::TooLarge);
        }
    }
    Err(if head.is_empty() {
        HeadError::Empty
    } else {
        HeadError::Malformed
    })
}

fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Parses an HTTP/1.x head without a body.
fn parse_head(head: &[u8]) -> Result<Request, HeadError> {
    const BAD: HeadError = HeadError::Malformed;
    if head.len() > MAX_HEAD {
        return Err(HeadError::TooLarge);
    }
    let text = String::from_utf8_lossy(head.strip_suffix(b"\r\n\r\n").ok_or(BAD)?);
    let mut lines = text.split("\r\n");
    let mut parts = lines.next().ok_or(BAD)?.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(BAD);
    };
    let minor = version.strip_prefix("HTTP/1.").ok_or(BAD)?;
    if !is_token(method)
        || !target.starts_with('/')
        || !target.bytes().all(|b| b.is_ascii_graphic())
        || minor.len() != 1
        || !minor.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(BAD);
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(BAD)?;
        let value = value.trim_matches([' ', '\t']);
        if !is_token(name) || value.chars().any(|c| c.is_control() && c != '\t') {
            return Err(BAD);
        }
        headers.push((name.to_string(), value.to_string()));
    }
    let request = Request {
        method: method.to_string(),
        path: target.split('?').next().unwrap_or(target).to_string(),
        headers,
    };
    // No request here may carry a body.
    if request.values("transfer-encoding").next().is_some()
        || request
            .values("content-length")
            .any(|v| v.is_empty() || !v.bytes().all(|b| b == b'0'))
    {
        return Err(BAD);
    }
    Ok(request)
}

// ---------------------------------------------------------------- response

struct Response {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

const TEXT: &str = "text/plain; charset=utf-8";
const JSON: &str = "application/json; charset=utf-8";

impl Response {
    fn text(status: u16) -> Self {
        Self {
            status,
            content_type: TEXT,
            body: format!("{status} {}\n", reason_phrase(status)).into_bytes(),
        }
    }

    fn asset(content_type: &'static str, body: &str) -> Self {
        Self {
            status: 200,
            content_type,
            body: body.as_bytes().to_vec(),
        }
    }

    fn json(status: u16, value: &impl Serialize) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self {
                status,
                content_type: JSON,
                body,
            },
            Err(_) => Self::text(500),
        }
    }

    fn error(status: u16, message: &str) -> Self {
        Self::json(status, &serde_json::json!({ "error": message }))
    }

    fn to_bytes(&self, head_only: bool) -> Vec<u8> {
        let allow = if self.status == 405 {
            "Allow: GET\r\n"
        } else {
            ""
        };
        let length = if head_only { 0 } else { self.body.len() };
        let mut bytes = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {length}\r\n\
             Connection: close\r\n{allow}{SECURITY_HEADERS}\r\n",
            self.status,
            reason_phrase(self.status),
            self.content_type,
        )
        .into_bytes();
        if !head_only {
            bytes.extend_from_slice(&self.body);
        }
        bytes
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

// ---------------------------------------------------------------- routes

struct Board {
    host: String,
    origin: String,
    key: String,
    cache: Arc<Cache<Snapshot>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotBody<'a> {
    snapshot: &'a Snapshot,
    age_seconds: u64,
    refreshing: bool,
    refresh_error: Option<String>,
}

#[derive(Serialize)]
struct CardBody<'a> {
    id: &'a str,
    path: &'a str,
    worktree: &'a str,
    revision: String,
    text: String,
}

/// Compares without stopping at the first difference.
fn keys_equal(given: &str, expected: &str) -> bool {
    given.len() == expected.len()
        && std::hint::black_box(
            given
                .bytes()
                .zip(expected.bytes())
                .fold(0u8, |difference, (a, b)| difference | (a ^ b)),
        ) == 0
}

/// The checks that every request passes before routing, in this order.
fn check(request: &Request, host: &str, origin: &str, key: &str) -> Result<(), u16> {
    let mut hosts = request.values("host");
    if hosts.next() != Some(host) || hosts.next().is_some() {
        return Err(403);
    }
    if request.values("origin").any(|value| value != origin) {
        return Err(403);
    }
    // A link in a web chat opens the page as a cross-site navigation. The page
    // holds no data, so only that case is allowed.
    let opens_page = request.path == "/"
        && request.values("sec-fetch-mode").eq(["navigate"])
        && request.values("sec-fetch-dest").eq(["document"]);
    if !opens_page
        && request
            .values("sec-fetch-site")
            .any(|value| value != "same-origin" && value != "none")
    {
        return Err(403);
    }
    if request.method != "GET" {
        return Err(405);
    }
    if request.path.starts_with("/api/") {
        let mut keys = request.values("x-board-key");
        let valid = keys.next().is_some_and(|given| keys_equal(given, key));
        if !valid || keys.next().is_some() {
            return Err(401);
        }
    }
    Ok(())
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut input = text.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let digit = |b: Option<u8>| char::from(b?).to_digit(16);
            let value = digit(input.next())? * 16 + digit(input.next())?;
            bytes.push(u8::try_from(value).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

impl Board {
    fn new(port: u16, key: String, cache: Arc<Cache<Snapshot>>) -> Self {
        let host = format!("127.0.0.1:{port}");
        Self {
            origin: format!("http://{host}"),
            host,
            key,
            cache,
        }
    }

    fn respond(&self, request: &Request) -> Response {
        if let Err(status) = check(request, &self.host, &self.origin, &self.key) {
            return Response::text(status);
        }
        match request.path.as_str() {
            "/" => Response::asset("text/html; charset=utf-8", INDEX_HTML),
            "/board.css" => Response::asset("text/css; charset=utf-8", BOARD_CSS),
            "/board.js" => Response::asset("text/javascript; charset=utf-8", BOARD_JS),
            "/view.js" => Response::asset("text/javascript; charset=utf-8", VIEW_JS),
            "/api/snapshot" => {
                let cached = self.cache.get();
                Response::json(
                    200,
                    &SnapshotBody {
                        snapshot: &cached.value,
                        age_seconds: cached.age.as_secs(),
                        refreshing: cached.refreshing,
                        refresh_error: cached.error,
                    },
                )
            }
            path => match path.strip_prefix("/api/cards/") {
                Some(id) => self.card(id),
                None => Response::text(404),
            },
        }
    }

    /// The ID is only compared with the cards of the current snapshot; the
    /// file path always comes from the snapshot.
    fn card(&self, encoded_id: &str) -> Response {
        let snapshot = self.cache.peek();
        let id = percent_decode(encoded_id);
        let found = id
            .as_deref()
            .and_then(|id| snapshot.cards.iter().find(|card| card.id == id));
        let Some(card) = found else {
            return Response::error(404, "no card has this ID");
        };
        read_card(card)
    }
}

fn read_card(card: &CardView) -> Response {
    const GONE: &str = "the card file is gone or cannot be read";
    let mut bytes = Vec::new();
    let read = card
        .file
        .metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)
        .and_then(|_| File::open(&card.file).ok())
        .and_then(|file| file.take(MAX_CARD + 1).read_to_end(&mut bytes).ok());
    if read.is_none() {
        return Response::error(404, GONE);
    }
    if bytes.len() as u64 > MAX_CARD {
        return Response::error(413, "the card file is larger than 1 MiB");
    }
    let revision = format!("{:x}", Sha256::digest(&bytes));
    let Ok(text) = String::from_utf8(bytes) else {
        return Response::error(404, GONE);
    };
    Response::json(
        200,
        &CardBody {
            id: &card.id,
            path: &card.path,
            worktree: &card.worktree,
            revision,
            text,
        },
    )
}

// ---------------------------------------------------------------- sockets

/// One slot of a connection limit; freed on drop.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(counter: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        if counter.fetch_add(1, Ordering::SeqCst) < limit {
            Some(Self(Arc::clone(counter)))
        } else {
            counter.fetch_sub(1, Ordering::SeqCst);
            None
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn accept(listener: &TcpListener, board: &Arc<Board>) {
    let serving = Arc::new(AtomicUsize::new(0));
    let refusing = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        // A failed spawn drops the stream and frees its slot.
        if let Some(slot) = Slot::take(&serving, MAX_CONNECTIONS) {
            let board = Arc::clone(board);
            let _ = thread::Builder::new().spawn(move || {
                let _slot = slot;
                serve(stream, &board);
            });
        } else if let Some(slot) = Slot::take(&refusing, MAX_CONNECTIONS) {
            let _ = thread::Builder::new().spawn(move || {
                let _slot = slot;
                send(stream, &Response::text(503).to_bytes(false));
            });
        }
    }
}

fn serve(mut stream: TcpStream, board: &Board) {
    let deadline = Instant::now() + HEAD_DEADLINE;
    let head = read_head(|buffer| {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        stream.read(buffer)
    });
    let bytes = match head.and_then(|head| parse_head(&head)) {
        Ok(request) => board.respond(&request).to_bytes(request.method == "HEAD"),
        Err(HeadError::Empty) => return,
        Err(HeadError::Malformed) => Response::text(400).to_bytes(false),
        Err(HeadError::TooLarge) => Response::text(431).to_bytes(false),
    };
    send(stream, &bytes);
}

/// Writes the response and closes. Unread input is drained briefly, because
/// closing over it can reset the connection before the client has the answer.
fn send(mut stream: TcpStream, bytes: &[u8]) {
    let written = stream
        .set_write_timeout(Some(WRITE_TIMEOUT))
        .and_then(|()| stream.write_all(bytes));
    if written.is_err() || stream.shutdown(Shutdown::Write).is_err() {
        return;
    }
    if stream
        .set_read_timeout(Some(Duration::from_millis(200)))
        .is_err()
    {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut rest = [0u8; 4096];
    let mut drained = 0;
    while drained < 64 * 1024 && Instant::now() < deadline {
        match stream.read(&mut rest) {
            Ok(0) | Err(_) => break,
            Ok(count) => drained += count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const HOST: &str = "127.0.0.1:4000";
    const ORIGIN: &str = "http://127.0.0.1:4000";

    fn parse(head: &str) -> Result<Request, HeadError> {
        parse_head(head.as_bytes())
    }

    fn read_all(mut data: &[u8]) -> Result<Vec<u8>, HeadError> {
        read_head(|buffer| data.read(buffer))
    }

    #[test]
    fn head_parser_accepts_get_and_drops_the_query() {
        let request =
            parse("GET /api/snapshot?x=1 HTTP/1.1\r\nHost: a\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        assert_eq!(
            (request.method.as_str(), request.path.as_str()),
            ("GET", "/api/snapshot")
        );
        assert_eq!(request.values("HOST").collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn head_parser_rejects_malformed_heads_and_bodies() {
        for head in [
            "",
            "\r\n\r\n",
            "GET /\r\n\r\n",
            "GET  / HTTP/1.1\r\n\r\n",
            "GET / HTTP/2.0\r\n\r\n",
            "GET http://a/ HTTP/1.1\r\n\r\n",
            "GET / HTTP/1.1\nHost: a\n\n",
            "GET / HTTP/1.1\r\nHost a\r\n\r\n",
            "GET / HTTP/1.1\r\nHost : a\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\r\n folded\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\0\r\n\r\n",
            "GET / HTTP/1.1\r\nContent-Length: 3\r\n\r\n",
            "GET / HTTP/1.1\r\nContent-Length: x\r\n\r\n",
            "GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
        ] {
            assert_eq!(parse(head).unwrap_err(), HeadError::Malformed, "{head:?}");
        }
        assert_eq!(
            parse_head(b"\xff\xfe\r\n\r\n").unwrap_err(),
            HeadError::Malformed
        );
    }

    #[test]
    fn head_reader_limits_size_and_time() {
        let long = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD));
        assert_eq!(read_all(long.as_bytes()), Err(HeadError::TooLarge));
        assert_eq!(read_all(&[b'a'; MAX_HEAD + 1]), Err(HeadError::TooLarge));
        assert_eq!(read_all(b""), Err(HeadError::Empty));
        assert_eq!(read_all(b"GET / HT"), Err(HeadError::Malformed));
        assert_eq!(
            read_all(b"GET / HTTP/1.1\r\n\r\nrest").unwrap(),
            b"GET / HTTP/1.1\r\n\r\n"
        );
        // One byte per read, then the deadline: the loop must end.
        let mut left = 3;
        let drip = read_head(|buffer| {
            if left == 0 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            left -= 1;
            buffer[0] = b'G';
            Ok(1)
        });
        assert_eq!(drip, Err(HeadError::Malformed));
    }

    fn checked(method: &str, path: &str, headers: &str) -> Result<(), u16> {
        let request = parse(&format!("{method} {path} HTTP/1.1\r\n{headers}\r\n")).unwrap();
        check(&request, HOST, ORIGIN, "secret")
    }

    #[test]
    fn checks_run_in_order() {
        let host = "Host: 127.0.0.1:4000\r\n";
        let with = |extra: &str| format!("{host}{extra}\r\n");
        assert_eq!(checked("GET", "/", host), Ok(()));
        for headers in [
            String::new(),
            "Host: localhost:4000\r\n".to_string(),
            format!("{host}{host}"),
            with("Origin: null"),
            with("Origin: http://127.0.0.1:4001"),
            with("Sec-Fetch-Site: cross-site"),
            with("Sec-Fetch-Site: same-site"),
        ] {
            // Host, Origin and fetch metadata come before method and key.
            assert_eq!(
                checked("POST", "/api/snapshot", &headers),
                Err(403),
                "{headers}"
            );
        }
        assert_eq!(checked("POST", "/api/snapshot", host), Err(405));
        assert_eq!(checked("HEAD", "/", host), Err(405));
        assert_eq!(checked("GET", "/api/snapshot", host), Err(401));
        assert_eq!(checked("GET", "/api/unknown", host), Err(401));
        assert_eq!(
            checked("GET", "/api/snapshot", &with("X-Board-Key: Secret")),
            Err(401)
        );
        let good = with(&format!(
            "X-Board-Key: secret\r\nOrigin: {ORIGIN}\r\nSec-Fetch-Site: same-origin"
        ));
        assert_eq!(checked("GET", "/api/snapshot", &good), Ok(()));
        assert_eq!(checked("GET", "/", &with("Sec-Fetch-Site: none")), Ok(()));
        // A click on the link in a web chat, but no frame, script or data route.
        let click = |path, dest: &str| {
            let fetch = "Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: navigate";
            let headers = with(&format!(
                "X-Board-Key: secret\r\n{fetch}\r\nSec-Fetch-Dest: {dest}"
            ));
            checked("GET", path, &headers)
        };
        assert_eq!(click("/", "document"), Ok(()));
        assert_eq!(click("/", "iframe"), Err(403));
        assert_eq!(click("/board.js", "document"), Err(403));
        assert_eq!(click("/api/snapshot", "document"), Err(403));
    }

    #[test]
    fn keys_compare_whole_values() {
        assert!(keys_equal("abc", "abc"));
        for other in ["", "ab", "abd", "xbc", "abcd"] {
            assert!(!keys_equal(other, "abc"), "{other}");
        }
    }

    #[test]
    fn absolute_paths_are_detected() {
        for text in [
            "read C:\\x\\y",
            "in c:/x",
            "open /srv/a",
            "`/etc`",
            "\\\\server\\s",
        ] {
            assert!(has_absolute_path(text), "{text}");
        }
        for text in [
            "invalid TOML in .github/harness.toml: x",
            "refs/a/b and/or",
            "1 | a = [",
        ] {
            assert!(!has_absolute_path(text), "{text}");
        }
    }

    fn wait<T: Send + Sync + 'static>(cache: &Cache<T>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while cache.state().refreshing {
            assert!(Instant::now() < deadline, "the refresh did not end");
            thread::yield_now();
        }
    }

    #[test]
    fn concurrent_requests_start_one_build() {
        let builds = Arc::new(AtomicUsize::new(0));
        let (release, blocked) = mpsc::channel::<()>();
        let blocked = Mutex::new(blocked);
        let counter = Arc::clone(&builds);
        let cache = Cache::new(1, Duration::ZERO, move || {
            counter.fetch_add(1, Ordering::SeqCst);
            blocked.lock().unwrap().recv().unwrap();
            Ok(2)
        });
        let requests: Vec<_> = (0..2)
            .map(|_| {
                let cache = Arc::clone(&cache);
                thread::spawn(move || cache.get())
            })
            .collect();
        for request in requests {
            let cached = request.join().unwrap();
            assert_eq!((*cached.value, cached.refreshing), (1, true));
        }
        release.send(()).unwrap();
        wait(&cache);
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        assert_eq!(*cache.peek(), 2);
    }

    #[test]
    fn failed_or_panicking_build_keeps_the_old_value_and_allows_a_retry() {
        let builds = AtomicUsize::new(0);
        let cache = Cache::new(1, Duration::ZERO, move || {
            match builds.fetch_add(1, Ordering::SeqCst) {
                0 => Err("broken".to_string()),
                1 => panic!("expected test panic"),
                _ => Ok(2),
            }
        });
        for expected in ["broken", "internal error"] {
            cache.get();
            wait(&cache);
            let state = cache.state();
            assert_eq!(*state.value, 1);
            assert!(state.error.as_deref().unwrap().contains(expected));
        }
        cache.get();
        wait(&cache);
        assert_eq!(*cache.peek(), 2);
        assert_eq!(cache.state().error, None);
    }

    #[test]
    fn fresh_value_starts_no_build() {
        let cache = Cache::new(1, Duration::from_secs(3600), || {
            Err("must not run".to_string())
        });
        assert!(!cache.get().refreshing);
    }

    #[test]
    fn connection_slots_are_limited_and_freed() {
        let counter = Arc::new(AtomicUsize::new(0));
        let first = Slot::take(&counter, 1).unwrap();
        assert!(Slot::take(&counter, 1).is_none());
        drop(first);
        assert!(Slot::take(&counter, 1).is_some());
    }
}
