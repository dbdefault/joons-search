//! Transparent HTTP/1.1 client for internal-network upstream services.
//! No retries, no redirects hidden, no ranking, no filtering.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub original_bytes: usize,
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
    request_with_timeout(
        method,
        url,
        headers,
        body,
        Duration::from_secs(timeout_secs),
    )
}

pub fn request_with_timeout(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    if timeout.is_zero() {
        return Err("request timed out (total deadline exceeded)".to_string());
    }
    let parsed = parse_http_url(url)?;
    let start = Instant::now();
    let deadline = start + timeout;
    let remaining = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| "request timed out (total deadline exceeded)".to_string())
    };
    let addrs: Vec<_> = format!("{}:{}", parsed.host, parsed.port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed for {}: {e}", parsed.host))?
        .collect();
    if addrs.is_empty() {
        return Err(format!(
            "no socket address found for {}:{}",
            parsed.host, parsed.port
        ));
    }

    let mut last_err = None;
    let mut stream = None;
    for addr in addrs {
        let rem = remaining()?;
        match TcpStream::connect_timeout(&addr, rem) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last_err = Some(format!("connection failed to {addr}: {e}")),
        }
    }
    let mut stream =
        stream.ok_or_else(|| last_err.unwrap_or_else(|| "connection failed".into()))?;
    let rem = remaining()?;
    stream
        .set_write_timeout(Some(rem))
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

    const MAX_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let rem = remaining()?;
        stream
            .set_read_timeout(Some(rem))
            .map_err(|e| format!("set_read_timeout failed: {e}"))?;
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.len() as u64 > MAX_RESPONSE_BYTES {
                    return Err("response exceeds 64 MiB limit".to_string());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err("request timed out (total deadline exceeded)".to_string());
            }
            Err(e) => return Err(format!("read response failed: {e}")),
        }
    }
    let elapsed_ms = start.elapsed().as_millis();

    parse_http_response(&raw, elapsed_ms, method)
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
        if !size_str.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid chunk size".into());
        }
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("invalid chunk size: {size_str}"))?;
        data = &data[line_end + 2..];
        if size == 0 {
            // The last chunk ends the data, but the trailer section still
            // needs its terminating empty line (RFC 9112 section 7.1).
            if !data.starts_with(b"\r\n") && !data.windows(4).any(|w| w == b"\r\n\r\n") {
                return Err("incomplete chunked trailer section".into());
            }
            break;
        }
        if data.len() < size {
            return Err("truncated chunk body".to_string());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if !data.starts_with(b"\r\n") {
            return Err("truncated chunk terminator".to_string());
        }
        data = &data[2..];
    }
    Ok(out)
}

fn parse_http_response(raw: &[u8], elapsed_ms: u128, method: &str) -> Result<HttpResponse, String> {
    let mut rest = raw;
    let (header_str, body_raw, status) = loop {
        let sep = rest
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| "malformed HTTP response (missing header separator)".to_string())?;
        let header_str = String::from_utf8_lossy(&rest[..sep]);
        let after = &rest[sep + 4..];
        let status_line = header_str
            .lines()
            .next()
            .ok_or_else(|| "malformed HTTP response (empty status line)".to_string())?;
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| format!("malformed HTTP status line: {status_line}"))?;
        // Per RFC 9110 section 15.2, skip 1xx interim responses (except 101 Switching Protocols).
        if (100..200).contains(&status) && status != 101 {
            rest = after;
            continue;
        }
        break (header_str, after, status);
    };

    // RFC 9112 section 6.3. Check byte framing before decoding text.
    let fields = |key: &'static str| {
        header_str
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .filter(move |(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.trim())
    };
    let decoded = if method == "HEAD"
        || matches!(status, 101 | 204 | 304)
        || (method == "CONNECT" && (200..300).contains(&status))
    {
        Vec::new()
    } else if let Some(codings) = fields("Transfer-Encoding").last() {
        if codings
            .rsplit(',')
            .next()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("chunked"))
        {
            decode_chunked(body_raw)?
        } else {
            body_raw.to_vec()
        }
    } else {
        let mut length = None;
        for field in fields("Content-Length") {
            for value in field.split(',').map(str::trim) {
                let n = value
                    .parse::<usize>()
                    .map_err(|_| "invalid Content-Length")?;
                if value.starts_with('+') || length.is_some_and(|previous| previous != n) {
                    return Err("invalid Content-Length".into());
                }
                length = Some(n);
            }
        }
        let expected = length.unwrap_or(body_raw.len());
        body_raw
            .get(..expected)
            .ok_or_else(|| {
                format!(
                    "incomplete HTTP body: expected {expected} bytes, received {}",
                    body_raw.len()
                )
            })?
            .to_vec()
    };

    Ok(HttpResponse {
        status,
        original_bytes: decoded.len(),
        body: String::from_utf8(decoded)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
        elapsed_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_close_is_not_a_complete_response() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nok")
                .unwrap();
        });
        let result = request("GET", &url, &[], None, 3);
        server.join().unwrap();
        assert_eq!(
            result.unwrap_err(),
            "incomplete HTTP body: expected 5 bytes, received 2"
        );
    }

    #[test]
    fn fixed_lengths_count_wire_bytes_before_text_decoding() {
        for length in ["3", "03", "3, 3", "3\r\nContent-Length: 3"] {
            let raw = format!("HTTP/1.1 200 OK\r\ncOnTeNt-LeNgTh: {length}\r\n\r\n한");
            let res = parse_http_response(raw.as_bytes(), 7, "GET").unwrap();
            assert_eq!(res.body, "한");
            assert_eq!(res.elapsed_ms, 7);
        }
        for length in [
            "",
            "+2",
            "-1",
            "invalid",
            "2, 3",
            "2\r\nContent-Length: 3",
            "18446744073709551616",
        ] {
            let raw = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\nok");
            assert!(
                parse_http_response(raw.as_bytes(), 1, "GET").is_err(),
                "{length}"
            );
        }
        let extra = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokextra";
        assert_eq!(parse_http_response(extra, 1, "GET").unwrap().body, "ok");
        let zero = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(parse_http_response(zero, 1, "GET").unwrap().body, "");
    }

    #[test]
    fn messages_without_bodies_and_transfer_codings_keep_their_framing() {
        for (method, status) in [
            ("HEAD", 200),
            ("GET", 204),
            ("GET", 304),
            ("GET", 101),
            ("CONNECT", 200),
        ] {
            for field in ["Content-Length: 55", "Transfer-Encoding: chunked"] {
                let raw = format!("HTTP/1.1 {status} test\r\n{field}\r\n\r\n");
                let res = parse_http_response(raw.as_bytes(), 0, method).unwrap();
                assert_eq!(res.status, status);
                assert!(res.body.is_empty());
            }
        }
        let chunked = b"HTTP/1.1 200 OK\r\nContent-Length: 42\r\nTransfer-Encoding: Chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n";
        assert_eq!(parse_http_response(chunked, 0, "GET").unwrap().body, "ok");
        let close = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nok";
        assert_eq!(parse_http_response(close, 0, "GET").unwrap().body, "ok");
        let interim = b"HTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 404 Missing\r\nContent-Length: 9\r\n\r\ngone";
        assert!(
            parse_http_response(interim, 0, "GET")
                .unwrap_err()
                .contains("incomplete HTTP body")
        );
    }

    #[test]
    fn skips_1xx_interim_responses_and_returns_final_status() {
        let raw = b"HTTP/1.1 103 Early Hints\r\nLink: </style.css>; rel=preload\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let resp = parse_http_response(raw, 5, "GET").unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, "ok");
    }

    #[test]
    fn decoded_body_preserves_unicode_and_invalid_bytes() {
        for text in ["", "한글 中 \u{fffd}", &"a".repeat(65537)] {
            let raw = format!("HTTP/1.1 200 OK\r\n\r\n{text}");
            assert_eq!(
                parse_http_response(raw.as_bytes(), 1, "GET").unwrap().body,
                text
            );
        }
        for raw in [
            &b"HTTP/1.1 200 OK\r\n\r\na\xff"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\na\xff\r\n0\r\n\r\n"[..],
        ] {
            assert_eq!(
                parse_http_response(raw, 1, "GET").unwrap().body,
                "a\u{fffd}"
            );
        }
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\n\xe4\r\n2\r\n\xb8\xad\r\n0\r\n\r\n";
        assert_eq!(parse_http_response(raw, 1, "GET").unwrap().body, "中");
    }

    #[test]
    fn chunked_requires_the_empty_line_after_the_last_chunk_and_any_trailers() {
        let wire = b"2\r\nok\r\n0\r\n";
        for tail in [
            &b""[..],
            b"\r",
            b"X-Info: yes\r\n",
            b"X-Info: yes\r\nOther: no",
        ] {
            assert!(
                decode_chunked(&[wire.as_slice(), tail].concat()).is_err(),
                "{tail:?}"
            );
        }
        assert!(decode_chunked(b"+0\r\n\r\n").is_err());
        for body in [
            &b"2\r\nok\r\n0\r\n\r\n"[..],
            b"2;tag=v\r\nok\r\n00;end=yes\r\nX-Info: yes\r\n\r\n",
        ] {
            assert_eq!(decode_chunked(body).unwrap(), b"ok");
        }
    }

    #[test]
    fn rejects_truncated_chunk_terminator() {
        let err = decode_chunked(b"2\r\nok").unwrap_err();
        assert_eq!(err, "truncated chunk terminator");
    }

    #[test]
    fn total_deadline_stops_slow_trickle_response_while_fast_succeeds() {
        use std::net::TcpListener;
        use std::thread;

        let slow = TcpListener::bind("127.0.0.1:0").unwrap();
        let slow_addr = slow.local_addr().unwrap();
        let slow_handle = thread::spawn(move || {
            if let Ok((mut s, _)) = slow.accept() {
                let mut req_buf = [0u8; 256];
                let _ = s.read(&mut req_buf);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n");
                for _ in 0..20 {
                    thread::sleep(Duration::from_millis(60));
                    if s.write_all(b"x").is_err() {
                        break;
                    }
                }
            }
        });
        let err = request_with_timeout(
            "GET",
            &format!("http://{slow_addr}/slow"),
            &[],
            None,
            Duration::from_millis(220),
        )
        .unwrap_err();
        assert!(err.contains("total deadline exceeded"), "{err}");
        let _ = slow_handle.join();

        let fast = TcpListener::bind("127.0.0.1:0").unwrap();
        let fast_addr = fast.local_addr().unwrap();
        let fast_handle = thread::spawn(move || {
            if let Ok((mut s, _)) = fast.accept() {
                let mut req_buf = [0u8; 256];
                let _ = s.read(&mut req_buf);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            }
        });
        let ok = request_with_timeout(
            "GET",
            &format!("http://{fast_addr}/fast"),
            &[],
            None,
            Duration::from_millis(500),
        )
        .unwrap();
        assert_eq!(ok.status, 200);
        assert_eq!(ok.body, "ok");
        let _ = fast_handle.join();
    }
}
