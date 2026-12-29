use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};

const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
/// What pcbcraft calls itself.
pub const CLIENT: &str = concat!("pcbcraft/", env!("CARGO_PKG_VERSION"));
const ATTEMPTS: u32 = 3;

pub struct HttpBody {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// One agent per process: the agent owns the keep-alive pool, so repeated
/// catalog lookups reuse the TLS connection instead of handshaking each time.
/// Timeouts are set per request.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::AgentBuilder::new().build())
}

/// Sends a request, retrying a few times with backoff on HTTP 429 and 5xx,
/// and on a transport failure such as a timeout or a reset connection.
/// `request` builds a fresh request per attempt; `body` is sent as the payload.
pub fn send_with_retry(
    request: impl Fn() -> ureq::Request,
    body: Option<&str>,
) -> Result<ureq::Response, Box<ureq::Error>> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let sent = match body {
            Some(body) => request().send_string(body),
            None => request().call(),
        };
        match sent {
            Err(ureq::Error::Status(code, response)) if attempt < ATTEMPTS => {
                let retry_after = response
                    .header("retry-after")
                    .and_then(|text| text.trim().parse::<u64>().ok());
                match retry_delay(code, attempt, retry_after) {
                    Some(delay) => std::thread::sleep(delay),
                    None => return Err(Box::new(ureq::Error::Status(code, response))),
                }
            }
            Err(ureq::Error::Transport(_)) if attempt < ATTEMPTS => {
                std::thread::sleep(Duration::from_millis(
                    500 * 2u64.pow(attempt.saturating_sub(1).min(4)),
                ));
            }
            other => return other.map_err(Box::new),
        }
    }
}

/// Backoff before the next attempt, or `None` when the status is not worth retrying.
/// A server `Retry-After` is honoured up to five seconds.
pub fn retry_delay(status: u16, attempt: u32, retry_after: Option<u64>) -> Option<Duration> {
    if status != 429 && !(500..600).contains(&status) {
        return None;
    }
    let backoff = Duration::from_millis(500 * 2u64.pow(attempt.saturating_sub(1).min(4)));
    let server = retry_after.map(|secs| Duration::from_secs(secs.min(5)));
    Some(server.map_or(backoff, |server| server.max(backoff)))
}

pub fn post_json(url: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
    let payload = body.to_string();
    let response = send_with_retry(
        || {
            agent()
                .post(url)
                .timeout(Duration::from_secs(60))
                .set("Content-Type", "application/json")
                .set("Accept", "application/json")
                .set("User-Agent", CLIENT)
        },
        Some(&payload),
    )
    .map_err(|err| anyhow::anyhow!("{url}: {err}"))?;
    let text = response
        .into_string()
        .with_context(|| format!("response {url}"))?;
    serde_json::from_str(&text).with_context(|| format!("JSON {url}"))
}

pub fn get_json(url: &str) -> Result<serde_json::Value> {
    let body = get_bytes(url, Duration::from_secs(60))?;
    serde_json::from_slice(&body.bytes).with_context(|| format!("JSON {url}"))
}

/// The whole body, unpacked when the server sends it as gzip. EasyEDA and LCSC keep
/// some files compressed and send them that way whatever `Accept-Encoding` asks.
pub fn read_body(response: ureq::Response) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    response.into_reader().read_to_end(&mut bytes)?;
    unpacked(bytes)
}

/// The content of gzip, and everything else as it is.
pub fn unpacked(bytes: Vec<u8>) -> std::io::Result<Vec<u8>> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes);
    }
    let mut plain = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes.as_slice()).read_to_end(&mut plain)?;
    Ok(plain)
}

/// File download.
pub fn get_bytes(url: &str, timeout: Duration) -> Result<HttpBody> {
    let response = send_with_retry(
        || {
            agent()
                .get(url)
                .timeout(timeout)
                .set("User-Agent", BROWSER)
                .set("Accept", "*/*")
                .set("Accept-Encoding", "identity")
        },
        None,
    )
    .map_err(|err| anyhow::anyhow!("{url}: {err}"))?;
    let content_type = response.header("content-type").unwrap_or("").to_string();
    let bytes = read_body(response).with_context(|| format!("response {url}"))?;
    Ok(HttpBody {
        bytes,
        content_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_shares_one_agent() {
        assert!(std::ptr::eq(agent(), agent()));
    }

    #[test]
    fn rate_limits_and_server_errors_are_retried_with_growing_backoff() {
        assert_eq!(retry_delay(429, 1, None), Some(Duration::from_millis(500)));
        assert_eq!(retry_delay(503, 2, None), Some(Duration::from_millis(1000)));
        assert_eq!(retry_delay(429, 1, Some(3)), Some(Duration::from_secs(3)));
        assert_eq!(retry_delay(429, 1, Some(600)), Some(Duration::from_secs(5)));
    }

    #[test]
    fn a_compressed_file_is_unpacked_and_any_other_is_left_alone() {
        use std::io::Write;
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        packed.write_all(b"v 0 0 0\n").unwrap();
        assert_eq!(unpacked(packed.finish().unwrap()).unwrap(), b"v 0 0 0\n");
        assert_eq!(unpacked(b"%PDF-1.7".to_vec()).unwrap(), b"%PDF-1.7");
    }

    #[test]
    fn client_errors_are_not_retried() {
        assert_eq!(retry_delay(404, 1, None), None);
        assert_eq!(retry_delay(400, 1, None), None);
    }
}
