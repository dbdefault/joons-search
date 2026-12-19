//! Transparent HTTP/1.1 client for internal-network upstream services.
//! No retries, no redirects hidden, no ranking, no filtering.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub elapsed_ms: u128,
}

#[derive(Debug)]
struct ParsedUrl {
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, String> {
    let rest = url.strip_prefix("http://").ok_or_else(|| {
        format!("only internal http:// URLs are supported by direct client: {url}")
    })?;
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        let parsed_port = p
            .parse::<u16>()
            .map_err(|_| format!("invalid port in URL: {url}"))?;
        (h.to_string(), parsed_port)
    } else {
        (authority.to_string(), 80)
    };
    if host.is_empty() {
        return Err(format!("empty host in URL: {url}"));
    }
    Ok(ParsedUrl {
        host,
        port,
        path_and_query,
    })
}

pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    timeout_secs: u64,
) -> Result<HttpResponse, String> {
    let parsed = parse_http_url(url)?;
    let timeout = Duration::from_secs(timeout_secs);
    let addr = format!("{}:{}", parsed.host, parsed.port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed for {}: {e}", parsed.host))?
        .next()
        .ok_or_else(|| {
            format!(
                "no socket address found for {}:{}",
                parsed.host, parsed.port
            )
        })?;

    let start = Instant::now();
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("connection failed to {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("set_read_timeout failed: {e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("set_write_timeout failed: {e}"))?;

    let body_bytes = body.unwrap_or("").as_bytes();
    let mut req = format!(
        "{method} {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n",
        parsed.path_and_query, parsed.host, parsed.port
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if body.is_some() {
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write headers failed: {e}"))?;
    if !body_bytes.is_empty() {
        stream
            .write_all(body_bytes)
            .map_err(|e| format!("write body failed: {e}"))?;
    }
    stream.flush().map_err(|e| format!("flush failed: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("read response failed: {e}"))?;
    let elapsed_ms = start.elapsed().as_millis();

    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response (missing header separator)".to_string())?;
    let header_str = String::from_utf8_lossy(&raw[..sep]);
    let body_raw = &raw[sep + 4..];

    let status_line = header_str
        .lines()
        .next()
        .ok_or_else(|| "malformed HTTP response (empty status line)".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("malformed HTTP status line: {status_line}"))?;

    let is_chunked = header_str.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    let decoded = if is_chunked {
        decode_chunked(body_raw)?
    } else {
        body_raw.to_vec()
    };

    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&decoded).into_owned(),
        elapsed_ms,
    })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| "malformed chunked body".to_string())?;
        let size_str = std::str::from_utf8(&data[..line_end])
            .map_err(|e| e.to_string())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("invalid chunk size: {size_str}"))?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return Err("truncated chunk body".to_string());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}
