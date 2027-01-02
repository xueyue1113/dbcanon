use std::future::Future;
use std::time::Duration;

use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{Error as ReqwestError, Response, StatusCode};

use crate::chat::ModelError;

pub const MAX_RETRIES: usize = 2;
const BACKOFF_MS: [u64; MAX_RETRIES] = [300, 900];
const MAX_RETRY_AFTER_MS: u64 = 3_000;

pub fn is_retryable_status(status: StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 502 | 503 | 504)
}

pub fn is_retryable_error(error: &ReqwestError) -> bool {
    error.is_timeout() || error.is_connect() || (error.is_request() && !error.is_builder())
}

pub fn parse_retry_after_ms(headers: &HeaderMap) -> Option<u64> {
    let raw = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    let seconds = raw.parse::<u64>().ok()?;
    Some(seconds.saturating_mul(1_000).min(MAX_RETRY_AFTER_MS))
}

pub fn retry_delay(attempt: usize, retry_after_ms: Option<u64>) -> Duration {
    let ms = match retry_after_ms {
        Some(value) => value.min(MAX_RETRY_AFTER_MS),
        None => BACKOFF_MS.get(attempt).copied().unwrap_or(900),
    };
    Duration::from_millis(ms)
}

fn format_request_error(label: &str, error: ReqwestError) -> ModelError {
    if label.is_empty() {
        ModelError::Request(error.to_string())
    } else {
        ModelError::Request(format!("{label}: {error}"))
    }
}

pub async fn send_with_retry<F, Fut>(label: &str, mut send_once: F) -> Result<Response, ModelError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Response, ReqwestError>>,
{
    let mut attempt = 0;
    loop {
        match send_once().await {
            Ok(response) => {
                if is_retryable_status(response.status()) && attempt < MAX_RETRIES {
                    let retry_after_ms = parse_retry_after_ms(response.headers());
                    let delay = retry_delay(attempt, retry_after_ms);
                    drop(response);
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                    continue;
                }
                return Ok(response);
            }
            Err(error) => {
                if is_retryable_error(&error) && attempt < MAX_RETRIES {
                    let delay = retry_delay(attempt, None);
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                    continue;
                }
                return Err(format_request_error(label, error));
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Utf8LineBuffer {
    bytes: Vec<u8>,
}

impl Utf8LineBuffer {
    pub(crate) fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    pub(crate) fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.bytes.extend_from_slice(chunk);
        let mut lines = Vec::new();
        while let Some(pos) = self.bytes.iter().position(|byte| *byte == b'\n') {
            let mut raw: Vec<u8> = self.bytes.drain(..=pos).collect();
            raw.pop();
            if raw.last() == Some(&b'\r') {
                raw.pop();
            }
            lines.push(String::from_utf8_lossy(&raw).into_owned());
        }
        lines
    }

    pub(crate) fn finish(mut self) -> Option<String> {
        if self.bytes.last() == Some(&b'\r') {
            self.bytes.pop();
        }
        if self.bytes.is_empty() {
            None
        } else {
            Some(String::from_utf8_lossy(&self.bytes).into_owned())
        }
    }
}

pub(crate) fn is_json_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("application/json"))
}

pub(crate) fn is_sse_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/event-stream"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_sequence_server(responses: Vec<&'static str>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        tokio::spawn(async move {
            for body in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let _ = socket.write_all(body.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        (format!("http://{addr}"), hits)
    }

    #[test]
    fn retry_status_matrix() {
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::BAD_GATEWAY));
        assert!(is_retryable_status(StatusCode::SERVICE_UNAVAILABLE));
        assert!(is_retryable_status(StatusCode::GATEWAY_TIMEOUT));

        assert!(!is_retryable_status(StatusCode::BAD_REQUEST));
        assert!(!is_retryable_status(StatusCode::UNAUTHORIZED));
        assert!(!is_retryable_status(StatusCode::FORBIDDEN));
        assert!(!is_retryable_status(StatusCode::NOT_FOUND));
        assert!(!is_retryable_status(StatusCode::OK));
    }

    #[test]
    fn retry_after_clamps_to_max() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("1"));
        assert_eq!(parse_retry_after_ms(&headers), Some(1_000));
        headers.insert(RETRY_AFTER, HeaderValue::from_static("120"));
        assert_eq!(parse_retry_after_ms(&headers), Some(MAX_RETRY_AFTER_MS));
        headers.insert(RETRY_AFTER, HeaderValue::from_static("not-a-number"));
        assert_eq!(parse_retry_after_ms(&headers), None);
    }

    #[test]
    fn utf8_line_buffer_handles_split_multibyte_and_crlf() {
        let full = "data: 中文测试\r\ndata: 结束\n";
        let bytes = full.as_bytes();
        let mut buf = Utf8LineBuffer::new();
        let mut out = Vec::new();
        for chunk in bytes.chunks(2) {
            out.extend(buf.push(chunk));
        }
        if let Some(tail) = buf.finish() {
            out.push(tail);
        }
        assert_eq!(out, vec!["data: 中文测试", "data: 结束"]);
    }

    #[tokio::test]
    async fn retries_on_429_and_503_until_success() {
        let (url, hits) = spawn_sequence_server(vec![
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 4\r\n\r\nbusy",
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\n\r\ndown",
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
        ])
        .await;
        let client = reqwest::Client::new();
        let response = send_with_retry("test", || client.get(&url).send())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.text().await.unwrap(), "ok");
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn does_not_retry_on_401() {
        let (url, hits) = spawn_sequence_server(vec![
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 6\r\n\r\ndenied",
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
        ])
        .await;
        let client = reqwest::Client::new();
        let response = send_with_retry("test", || client.get(&url).send())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}
