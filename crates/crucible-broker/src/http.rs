//! A minimal HTTP/1.1 client over `std::net`, for the local test double only.
//!
//! The destination of a real migration is reached over TLS, and docs/14 §6 #3
//! requires the broker to check the certificate name of every connection
//! against the allow-list of the identity's hosts. No TLS library is in the
//! inventory of docs/14 §10, so this client **refuses every URL that is not
//! `http://127.0.0.1:<port>` or `http://localhost:<port>`**: it can talk to
//! vaultsim, never to a remote host.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use crucible_core::error::{CrucibleError, ErrorCode, Result};

fn io(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(format!("broker http: {what}"))
}

/// An answer of the destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Status code.
    pub status: u16,
    /// Headers, names in lower case.
    pub headers: BTreeMap<String, String>,
    /// Body.
    pub body: Vec<u8>,
}

/// The loopback destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    host: String,
    port: u16,
}

impl Client {
    /// The client of `url`; only a loopback `http://` URL is accepted.
    pub fn new(url: &str) -> Result<Client> {
        let refused = || {
            CrucibleError::new(ErrorCode::InvalidArgument).with_address(
                "broker: only the local test double is reachable (http://127.0.0.1:<port>); \
                 TLS and the certificate allow-list of a real destination are not built",
            )
        };
        let rest = url.strip_prefix("http://").ok_or_else(refused)?;
        let authority = rest.trim_end_matches('/');
        let (host, port) = authority.rsplit_once(':').ok_or_else(refused)?;
        if host != "127.0.0.1" && host != "localhost" {
            return Err(refused());
        }
        let port: u16 = port.parse().map_err(|_| refused())?;
        Ok(Client {
            host: "127.0.0.1".to_string(),
            port,
        })
    }

    /// Sends one request and reads the whole answer (`Connection: close`).
    pub fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse> {
        let mut stream = TcpStream::connect((self.host.as_str(), self.port))
            .map_err(|_| io("the destination does not answer"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(120)))
            .map_err(|_| io("the connection"))?;
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nContent-Length: {}\r\n",
            self.host,
            self.port,
            body.len()
        );
        for (name, value) in headers {
            if name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                return Err(io("a header carries a line break"));
            }
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(body))
            .map_err(|_| io("the request cannot be written"))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|_| io("the answer cannot be read"))?;
        parse(&raw)
    }
}

/// Parses a whole HTTP/1.1 answer.
fn parse(raw: &[u8]) -> Result<HttpResponse> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| io("the answer has no header end"))?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| io("the header is not text"))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or_else(|| io("no status line"))?;
    let status: u16 = status_line
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| io("no status code"))?;
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let rest = &raw[split + 4..];
    let body = if headers
        .get("transfer-encoding")
        .is_some_and(|value| value.eq_ignore_ascii_case("chunked"))
    {
        dechunk(rest)?
    } else if let Some(length) = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
    {
        rest.get(..length)
            .ok_or_else(|| io("the body is shorter than its length"))?
            .to_vec()
    } else {
        rest.to_vec()
    };
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| io("a chunk has no size line"))?;
        let size_text =
            std::str::from_utf8(&rest[..line_end]).map_err(|_| io("a chunk size is not text"))?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| io("a chunk size is not hexadecimal"))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        let chunk = rest.get(..size).ok_or_else(|| io("a chunk is short"))?;
        out.extend_from_slice(chunk);
        rest = rest
            .get(size + 2..)
            .ok_or_else(|| io("a chunk is not closed"))?;
    }
}

/// `application/x-www-form-urlencoded` encoding of one value.
pub fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_loopback_http_url_is_accepted() {
        assert!(Client::new("http://127.0.0.1:8765").is_ok());
        assert!(Client::new("http://localhost:8765/").is_ok());
        for url in [
            "https://127.0.0.1:8765",
            "http://example.com:80",
            "http://10.0.0.1:8765",
            "http://127.0.0.1",
            "ftp://127.0.0.1:21",
        ] {
            assert!(Client::new(url).is_err(), "{url}");
        }
    }

    #[test]
    fn an_answer_is_parsed_with_length_or_chunks() {
        let plain = parse(
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-VaultAPI-ResponseDelay: 5\r\n\r\n{}extra",
        )
        .expect("parsed");
        assert_eq!(plain.status, 200);
        assert_eq!(plain.body, b"{}");
        assert_eq!(plain.headers["x-vaultapi-responsedelay"], "5");
        let chunked = parse(b"HTTP/1.1 429 Too Many\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n")
            .expect("parsed");
        assert_eq!(chunked.status, 429);
        assert_eq!(chunked.body, b"abcde");
    }

    #[test]
    fn a_form_value_is_encoded() {
        assert_eq!(form_encode("a b&c=d/é"), "a+b%26c%3Dd%2F%C3%A9");
    }
}
