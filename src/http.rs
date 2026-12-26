//! A very small HTTP/1.1 server for one local user: one thread and one
//! request per connection, no keep-alive, so no request can block another.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const MAX_HEAD: u64 = 32 * 1024;
const MAX_BODY: usize = 200 * 1024 * 1024;

pub struct Request {
    pub method: String,
    /// Path without the query string.
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, kind: &str, body: impl Into<Vec<u8>>) -> Self {
        Response { status, headers: vec![("Content-Type", kind.into())], body: body.into() }
    }
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
    fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            413 => "Payload Too Large",
            422 => "Unprocessable Entity",
            _ => "Internal Server Error",
        };
        let mut head = format!("HTTP/1.1 {} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n", self.status, self.body.len());
        head += "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n";
        for (k, v) in &self.headers {
            // Header values are ours, but never let one start a new line.
            head += &format!("{k}: {}\r\n", v.replace(['\r', '\n'], " "));
        }
        head += "\r\n";
        out.write_all(head.as_bytes())?;
        out.write_all(&self.body)?;
        out.flush()
    }
}

/// `Ok(None)` means the browser opened a connection and never used it.
fn read(stream: &TcpStream) -> io::Result<Option<Result<Request, Response>>> {
    let refuse = |code, text: &str| Ok(Some(Err(Response::new(code, "text/plain", text))));
    let mut input = BufReader::new(stream);
    let mut lines = Vec::new();
    let mut head = (&mut input).take(MAX_HEAD);
    loop {
        let mut line = String::new();
        if head.read_line(&mut line)? == 0 {
            return if lines.is_empty() { Ok(None) } else { refuse(400, "incomplete request") };
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        lines.push(line.to_string());
    }
    let mut first = lines.first().map(String::as_str).unwrap_or("").split(' ');
    let (Some(method), Some(target)) = (first.next(), first.next()) else { return refuse(400, "bad request line") };
    let headers: Vec<(String, String)> =
        lines[1..].iter().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect();
    let mut req = Request {
        method: method.into(),
        path: target.split('?').next().unwrap_or("/").into(),
        headers,
        body: Vec::new(),
    };
    let len = match req.header("Content-Length").map(str::parse::<usize>) {
        None => 0,
        Some(Ok(n)) if n <= MAX_BODY => n,
        Some(Ok(_)) => return refuse(413, "the file is too large"),
        Some(Err(_)) => return refuse(400, "bad content length"),
    };
    input.take(len as u64).read_to_end(&mut req.body)?;
    if req.body.len() < len {
        return refuse(400, "the upload broke off");
    }
    Ok(Some(Ok(req)))
}

/// Keeps a connection open until the other side goes away, which also shows
/// when a browser crashes or is killed.
pub fn hold(mut stream: &TcpStream) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nretry: 1000\n\n";
    let mut alive = stream.write_all(head.as_bytes()).is_ok();
    while alive {
        std::thread::sleep(Duration::from_secs(1));
        alive = stream.write_all(b":\n\n").is_ok();
    }
}

/// Accepts connections until the program ends. A handler that returns `None`
/// has dealt with the connection itself.
pub fn serve(listener: TcpListener, handle: impl Fn(Request, &TcpStream) -> Option<Response> + Send + Sync + 'static) {
    let handle = std::sync::Arc::new(handle);
    for stream in listener.incoming().flatten() {
        let handle = handle.clone();
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
            let _ = stream.set_nodelay(true);
            let answer = match read(&stream) {
                Ok(Some(Ok(r))) => match handle(r, &stream) {
                    Some(a) => a,
                    None => return,
                },
                Ok(Some(Err(r))) => r,
                _ => return,
            };
            let _ = answer.write(&mut &stream);
        });
    }
}
