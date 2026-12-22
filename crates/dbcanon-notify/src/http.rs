use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::error::NotifyError;

pub const DEFAULT_HTTP_TIMEOUT_SECS: u64 = 20;
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

pub trait HttpTransport {
    fn post_json(&self, url: &str, body: &str) -> Result<HttpResponse, NotifyError>;
}

#[derive(Debug, Clone)]
pub struct RustlsHttpClient {
    pub timeout: Duration,
}

impl Default for RustlsHttpClient {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(DEFAULT_HTTP_TIMEOUT_SECS),
        }
    }
}

impl RustlsHttpClient {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }
}

struct Endpoint {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_endpoint(url: &str) -> Result<Endpoint, NotifyError> {
    let trimmed = url.trim();
    if trimmed.contains('\r') || trimmed.contains('\n') {
        return Err(NotifyError::config(
            "webhook URL must not contain CR or LF characters",
        ));
    }
    let without_fragment = trimmed.split('#').next().unwrap_or(trimmed);
    let (secure, rest) = if let Some(rest) = without_fragment.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = without_fragment.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(NotifyError::config(format!(
            "webhook URL must start with http:// or https://, got {url}"
        )));
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(index) if rest.as_bytes()[index] == b'?' => {
            (&rest[..index], format!("/{}", &rest[index..]))
        }
        Some(index) => (&rest[..index], rest[index..].to_string()),
        None => (rest, "/".to_string()),
    };
    let authority = authority.rsplit('@').next().unwrap_or_default();
    if authority.is_empty() {
        return Err(NotifyError::config(format!(
            "webhook URL has no host: {url}"
        )));
    }
    let default_port = if secure { 443 } else { 80 };
    let (host, port) = if let Some(rest_v6) = authority.strip_prefix('[') {
        let Some((v6_host, after_bracket)) = rest_v6.split_once(']') else {
            return Err(NotifyError::config(format!(
                "webhook URL has an invalid IPv6 host: {url}"
            )));
        };
        if v6_host.is_empty() {
            return Err(NotifyError::config(format!(
                "webhook URL has no host: {url}"
            )));
        }
        let port = if let Some(port_text) = after_bracket.strip_prefix(':') {
            port_text.parse::<u16>().map_err(|_| {
                NotifyError::config(format!("webhook URL has an invalid port: {url}"))
            })?
        } else if after_bracket.is_empty() {
            default_port
        } else {
            return Err(NotifyError::config(format!(
                "webhook URL has an invalid host authority: {url}"
            )));
        };
        (v6_host.to_string(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port_text)) if !host.is_empty() => {
                let port = port_text.parse::<u16>().map_err(|_| {
                    NotifyError::config(format!("webhook URL has an invalid port: {url}"))
                })?;
                (host.to_string(), port)
            }
            _ => (authority.to_string(), default_port),
        }
    };
    Ok(Endpoint {
        secure,
        host,
        port,
        path: if path.is_empty() {
            "/".to_string()
        } else {
            path
        },
    })
}

fn build_request(endpoint: &Endpoint, body: &str) -> String {
    let default_port = if endpoint.secure { 443 } else { 80 };
    let formatted_host = if endpoint.host.contains(':') {
        format!("[{}]", endpoint.host)
    } else {
        endpoint.host.clone()
    };
    let host_header = if endpoint.port == default_port {
        formatted_host
    } else {
        format!("{formatted_host}:{}", endpoint.port)
    };
    format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: dbcanon-notify/0.1\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        endpoint.path,
        host_header,
        body.len(),
        body
    )
}

fn connect(endpoint: &Endpoint, timeout: Duration) -> Result<TcpStream, NotifyError> {
    let addresses = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|error| {
            NotifyError::transient(format!("cannot resolve {}: {error}", endpoint.host))
        })?;
    let mut last_error: Option<std::io::Error> = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => {
                stream.set_read_timeout(Some(timeout)).map_err(|error| {
                    NotifyError::transient(format!("cannot set the socket timeout: {error}"))
                })?;
                stream.set_write_timeout(Some(timeout)).map_err(|error| {
                    NotifyError::transient(format!("cannot set the socket timeout: {error}"))
                })?;
                return Ok(stream);
            }
            Err(error) => last_error = Some(error),
        }
    }
    let detail = last_error
        .map(|error| error.to_string())
        .unwrap_or_else(|| "no address resolved".to_string());
    Err(NotifyError::transient(format!(
        "cannot reach {}:{} ({detail}); check the host, the port and the network",
        endpoint.host, endpoint.port
    )))
}

fn tls_config() -> Arc<ClientConfig> {
    static TLS_CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    TLS_CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            Arc::new(
                ClientConfig::builder()
                    .with_root_certificates(roots)
                    .with_no_client_auth(),
            )
        })
        .clone()
}

fn io_transient(action: &str, error: std::io::Error) -> NotifyError {
    NotifyError::transient(format!("{action}: {error}"))
}

fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, NotifyError> {
    let mut out = Vec::new();
    let mut cursor = 0;
    loop {
        let line_end = raw[cursor..]
            .windows(2)
            .position(|window| window == b"\r\n")
            .map(|offset| cursor + offset)
            .ok_or_else(|| NotifyError::permanent("chunked response ended without a size line"))?;
        let size_text = String::from_utf8_lossy(&raw[cursor..line_end]);
        let size_text = size_text.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| NotifyError::permanent("chunked response has an invalid size line"))?;
        cursor = line_end + 2;
        if size == 0 {
            return Ok(out);
        }
        let Some(end) = cursor.checked_add(size) else {
            return Err(NotifyError::permanent("chunked response size overflow"));
        };
        if end > raw.len() {
            return Ok(out);
        }
        out.extend_from_slice(&raw[cursor..end]);
        let Some(next_cursor) = end.checked_add(2) else {
            return Ok(out);
        };
        cursor = next_cursor;
        if cursor > raw.len() {
            return Ok(out);
        }
    }
}

fn parse_response(raw: &[u8]) -> Result<HttpResponse, NotifyError> {
    if raw.is_empty() {
        return Err(NotifyError::transient(
            "the webhook endpoint closed the connection without a response",
        ));
    }
    let header_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| {
            NotifyError::transient("the webhook endpoint returned an incomplete HTTP response")
        })?;
    let headers = String::from_utf8_lossy(&raw[..header_end]).to_ascii_lowercase();
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| {
            NotifyError::transient("the webhook endpoint did not return an HTTP status code")
        })?;
    let payload = &raw[header_end + 4..];
    let body = if headers.contains("transfer-encoding: chunked") {
        decode_chunked(payload)?
    } else {
        payload.to_vec()
    };
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&body).to_string(),
    })
}

impl HttpTransport for RustlsHttpClient {
    fn post_json(&self, url: &str, body: &str) -> Result<HttpResponse, NotifyError> {
        let endpoint = parse_endpoint(url)?;
        let stream = connect(&endpoint, self.timeout)?;
        let request = build_request(&endpoint, body);
        let mut raw = Vec::new();
        if endpoint.secure {
            let server_name = ServerName::try_from(endpoint.host.clone()).map_err(|error| {
                NotifyError::config(format!(
                    "webhook host {} is not a valid TLS name: {error}",
                    endpoint.host
                ))
            })?;
            let connection = ClientConnection::new(tls_config(), server_name).map_err(|error| {
                NotifyError::permanent(format!("cannot start TLS for {}: {error}", endpoint.host))
            })?;
            let mut stream = StreamOwned::new(connection, stream);
            stream
                .write_all(request.as_bytes())
                .map_err(|error| io_transient("cannot send the webhook request", error))?;
            stream
                .flush()
                .map_err(|error| io_transient("cannot flush the webhook request", error))?;
            stream
                .take(MAX_RESPONSE_BYTES)
                .read_to_end(&mut raw)
                .map_err(|error| io_transient("cannot read the webhook response", error))?;
        } else {
            let mut stream = stream;
            stream
                .write_all(request.as_bytes())
                .map_err(|error| io_transient("cannot send the webhook request", error))?;
            stream
                .flush()
                .map_err(|error| io_transient("cannot flush the webhook request", error))?;
            stream
                .take(MAX_RESPONSE_BYTES)
                .read_to_end(&mut raw)
                .map_err(|error| io_transient("cannot read the webhook response", error))?;
        }
        parse_response(&raw)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn serve_once(response: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0u8; 8192];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(response);
            }
        });
        format!("http://{address}/hook")
    }

    #[test]
    fn plain_http_posts_json_and_reads_the_status() {
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"code\":0}",
        );
        let client = RustlsHttpClient::new(Duration::from_secs(5));
        let response = client.post_json(&url, "{\"text\":\"hi\"}").unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "{\"code\":0}");
    }

    #[test]
    fn chunked_responses_are_decoded() {
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"cod\r\n5\r\ne\":0}\r\n0\r\n\r\n",
        );
        let client = RustlsHttpClient::new(Duration::from_secs(5));
        let response = client.post_json(&url, "{}").unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "{\"code\":0}");
    }

    #[test]
    fn unsupported_schemes_and_broken_ports_are_configuration_errors() {
        let client = RustlsHttpClient::default();
        let scheme = client
            .post_json("ftp://example.com/hook", "{}")
            .unwrap_err();
        assert!(matches!(scheme, NotifyError::Config { .. }));
        let port = client
            .post_json("https://example.com:notaport/hook", "{}")
            .unwrap_err();
        assert!(matches!(port, NotifyError::Config { .. }));
    }

    #[test]
    fn unreachable_hosts_are_transient_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let client = RustlsHttpClient::new(Duration::from_millis(300));
        let url = format!("http://{address}/hook");
        let error = client.post_json(&url, "{}").unwrap_err();
        assert!(error.is_transient(), "{error}");
    }

    #[test]
    fn rejects_crlf_and_formats_non_default_host_port() {
        assert!(parse_endpoint("https://example.com/hook\r\nX-Injected: 1").is_err());
        let ep = parse_endpoint("https://hooks.example.com:8443?token=abc#frag").unwrap();
        assert_eq!(ep.host, "hooks.example.com");
        assert_eq!(ep.port, 8443);
        assert_eq!(ep.path, "/?token=abc");
        let req = build_request(&ep, "{}");
        assert!(req.contains("Host: hooks.example.com:8443\r\n"));
    }

    #[test]
    fn decode_chunked_rejects_size_overflow() {
        let raw = format!("{:x}\r\nabc\r\n", usize::MAX);
        let err = decode_chunked(raw.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("overflow"));
    }
}
