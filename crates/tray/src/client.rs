//! Talks to the agent's status API on this machine (crates/agent/src/status.rs), with the
//! standard library alone: one request per connection, as the API is tiny.

use crate::model::Status;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

#[derive(Debug, Clone, Copy)]
pub struct Agent {
    pub port: u16,
}

impl Agent {
    /// `GET /status`.
    pub fn status(&self) -> Result<Status, String> {
        let (code, body) = self.request("GET", "/status", None)?;
        if code != 200 {
            return Err(format!("status {code}"));
        }
        serde_json::from_slice(&body).map_err(|e| e.to_string())
    }

    pub fn pause(&self, paused: bool) -> Result<(), String> {
        self.expect_ok(if paused { "/pause" } else { "/resume" }, None)
    }

    pub fn set_power(&self, power: u32) -> Result<(), String> {
        self.expect_ok("/power", Some(&format!(r#"{{"power":{power}}}"#)))
    }

    /// `POST /session`: on a shared computer, what this session's person does.
    #[cfg(any(windows, test))]
    pub fn report(&self, session: u32, idle_ms: Option<u64>, screen: bool) -> Result<(), String> {
        self.expect_ok("/session", Some(&session_body(session, idle_ms, screen)))
    }

    fn expect_ok(&self, path: &str, body: Option<&str>) -> Result<(), String> {
        match self.request("POST", path, body)? {
            (200..=299, _) => Ok(()),
            (code, _) => Err(format!("{path}: status {code}")),
        }
    }

    /// One HTTP/1.1 request; the `x-swarm-agent` header is what lets this machine's
    /// programs, and only them, pause the agent.
    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<(u16, Vec<u8>), String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut s =
            TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        s.set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nx-swarm-agent: 1\r\n",
            self.port
        );
        if let Some(b) = body {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                b.len()
            ));
        }
        req.push_str("\r\n");
        req.push_str(body.unwrap_or(""));
        s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        parse_response(&raw)
    }
}

/// The body of `POST /session` (agent::sessions::Report).
#[cfg(any(windows, test))]
fn session_body(session: u32, idle_ms: Option<u64>, screen_busy: bool) -> String {
    serde_json::json!({ "session": session, "idle_ms": idle_ms, "screen_busy": screen_busy })
        .to_string()
}

/// The status code and body of a raw HTTP/1.1 response, chunked or not.
pub fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no end of headers")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let code = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("no status code")?;
    let body = &raw[split + 4..];
    let chunked = head
        .lines()
        .any(|l| l.to_ascii_lowercase().replace(' ', "") == "transfer-encoding:chunked");
    if !chunked {
        return Ok((code, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("bad chunk")?;
        let size = usize::from_str_radix(String::from_utf8_lossy(&rest[..line_end]).trim(), 16)
            .map_err(|_| "bad chunk size")?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok((code, out));
        }
        out.extend_from_slice(rest.get(..size).ok_or("short chunk")?);
        rest = rest.get(size + 2..).ok_or("short chunk")?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_report_reaches_the_agent_as_it_reads_it() {
        use std::io::BufRead;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let got = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let mut r = std::io::BufReader::new(s.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(n) = line.strip_prefix("Content-Length: ") {
                    length = n.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).unwrap();
            s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
            (head, String::from_utf8(body).unwrap())
        });
        Agent { port }.report(2, Some(1500), false).unwrap();
        let (head, body) = got.join().unwrap();
        assert!(head.starts_with("POST /session "));
        assert!(head.contains("x-swarm-agent: 1"));
        assert_eq!(body, r#"{"idle_ms":1500,"screen_busy":false,"session":2}"#);
    }

    #[test]
    fn plain_and_chunked_responses() {
        assert_eq!(
            parse_response(b"HTTP/1.1 204 No Content\r\nX: y\r\n\r\n").unwrap(),
            (204, vec![])
        );
        assert_eq!(
            parse_response(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi").unwrap(),
            (200, b"hi".to_vec())
        );
        assert_eq!(
            parse_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n3\r\nllo\r\n0\r\n\r\n")
                .unwrap(),
            (200, b"hello".to_vec())
        );
        assert!(parse_response(b"garbage").is_err());
    }

    /// Requests carry the host, the header and the body the agent expects.
    #[test]
    fn talks_to_the_agents_api() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in [
                r#"{"connected":true,"computing":1,"completed":3,"paused_here":false,"power":50}"#,
                "",
            ] {
                let (mut c, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap();
                seen.push(String::from_utf8_lossy(&buf[..n]).to_string());
                let code = if reply.is_empty() {
                    "204 No Content"
                } else {
                    "200 OK"
                };
                write!(
                    c,
                    "HTTP/1.1 {code}\r\ncontent-length: {}\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
            seen
        });
        let agent = Agent { port };
        let s = agent.status().unwrap();
        assert_eq!((s.computing, s.power), (1, 50));
        agent.set_power(25).unwrap();
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("GET /status HTTP/1.1\r\n"));
        assert!(seen[0].contains(&format!("Host: 127.0.0.1:{port}")));
        assert!(seen[1].starts_with("POST /power HTTP/1.1\r\n"));
        assert!(seen[1].contains("x-swarm-agent: 1") && seen[1].ends_with(r#"{"power":25}"#));
        // Nobody listening: an error, not a hang.
        drop(Agent { port }.status().unwrap_err());
    }
}
