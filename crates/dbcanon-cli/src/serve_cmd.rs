use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::thread;

use clap::Args;
use dbcanon_types::schema::SchemaTable;
use dbcanon_types::ScanSnapshot;
use serde::Serialize;

use crate::CliResult;

#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    #[arg(long, default_value = ".")]
    pub project_dir: String,
    #[arg(long, default_value_t = 8080)]
    pub port: u16,
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    #[arg(long, default_value = "L2")]
    pub max_level: String,
    #[arg(long, default_value_t = true)]
    pub readonly: bool,
    #[arg(long, default_value_t = false)]
    pub check_only: bool,
}

#[derive(Debug, Clone, Serialize)]
struct ServeTable {
    name: String,
    kind: String,
    comment: Option<String>,
    columns: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ServeSnapshot {
    pub max_level: String,
    tables: Vec<ServeTable>,
    tables_json: String,
    health_json: String,
    index_html: String,
}

impl ServeSnapshot {
    fn from_tables(tables: Vec<ServeTable>, max_level: String, readonly: bool) -> Self {
        let tables_json = serde_json::to_string(&tables).unwrap_or_else(|_| "[]".to_string());
        let health_json = serde_json::to_string(&serde_json::json!({
            "status": "ok",
            "readonly": readonly,
            "max_level": max_level,
            "table_count": tables.len(),
        }))
        .unwrap_or_else(|_| "{\"status\":\"ok\"}".to_string());
        let index_html = format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>dbcanon read-only catalog</title></head><body><h1>dbcanon read-only catalog</h1><p>Tables: {} | Max level: {} | Readonly: {}</p><ul><li><a href=\"/api/health\">/api/health</a></li><li><a href=\"/api/tables\">/api/tables</a></li><li><a href=\"/api/search?q=\">/api/search?q=</a></li></ul></body></html>",
            tables.len(),
            escape_html(&max_level),
            readonly
        );
        Self {
            max_level,
            tables,
            tables_json,
            health_json,
            index_html,
        }
    }

    pub fn load_from_dir(project_dir: &Path, max_level: String, readonly: bool) -> Self {
        let mut tables = Vec::new();
        let snapshot_path = project_dir.join("snapshot.json");
        if snapshot_path.exists() {
            if let Ok(raw) = fs::read_to_string(&snapshot_path) {
                if let Ok(snap) = serde_json::from_str::<ScanSnapshot>(&raw) {
                    tables = snap
                        .catalog
                        .tables
                        .into_iter()
                        .map(|t| ServeTable {
                            name: t.name,
                            kind: t.kind,
                            comment: t.comment,
                            columns: t.columns.into_iter().map(|c| c.name).collect(),
                        })
                        .collect();
                }
            }
        }
        if tables.is_empty() {
            let schema_path = project_dir.join("schema.json");
            if schema_path.exists() {
                if let Ok(raw) = fs::read_to_string(&schema_path) {
                    if let Ok(schema_tables) = serde_json::from_str::<Vec<SchemaTable>>(&raw) {
                        tables = schema_tables
                            .into_iter()
                            .map(|t| ServeTable {
                                name: t.name,
                                kind: t.kind,
                                comment: t.comment,
                                columns: t.columns.into_iter().map(|c| c.name).collect(),
                            })
                            .collect();
                    }
                }
            }
        }
        Self::from_tables(tables, max_level, readonly)
    }
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_query_param(query: &str, key: &str) -> String {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return url_decode(v);
            }
        }
    }
    String::new()
}

pub fn format_http_response(
    status: &str,
    content_type: &str,
    body: &str,
    head_only: bool,
    extra_headers: &[(&str, &str)],
) -> Vec<u8> {
    let mut header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        header.push_str(&format!("{k}: {v}\r\n"));
    }
    header.push_str("\r\n");
    let mut bytes = header.into_bytes();
    if !head_only {
        bytes.extend_from_slice(body.as_bytes());
    }
    bytes
}

pub fn handle_request_line(snapshot: &ServeSnapshot, request_line: &str) -> Vec<u8> {
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        return format_http_response(
            "405 Method Not Allowed",
            "application/json; charset=utf-8",
            "{\"error\":\"read-only server allows GET and HEAD only\"}",
            false,
            &[("Allow", "GET, HEAD")],
        );
    }
    let head_only = method == "HEAD";
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    match path {
        "/" | "/index.html" => format_http_response(
            "200 OK",
            "text/html; charset=utf-8",
            &snapshot.index_html,
            head_only,
            &[],
        ),
        "/api/health" => format_http_response(
            "200 OK",
            "application/json; charset=utf-8",
            &snapshot.health_json,
            head_only,
            &[],
        ),
        "/api/tables" => format_http_response(
            "200 OK",
            "application/json; charset=utf-8",
            &snapshot.tables_json,
            head_only,
            &[],
        ),
        "/api/search" => {
            let q = extract_query_param(query, "q").to_ascii_lowercase();
            let matches: Vec<&ServeTable> = if q.is_empty() {
                snapshot.tables.iter().collect()
            } else {
                snapshot
                    .tables
                    .iter()
                    .filter(|t| {
                        t.name.to_ascii_lowercase().contains(&q)
                            || t.comment
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&q)
                            || t.columns
                                .iter()
                                .any(|c| c.to_ascii_lowercase().contains(&q))
                    })
                    .collect()
            };
            let body = serde_json::to_string(&serde_json::json!({
                "query": q,
                "count": matches.len(),
                "results": matches,
            }))
            .unwrap_or_else(|_| "{\"count\":0,\"results\":[]}".to_string());
            format_http_response(
                "200 OK",
                "application/json; charset=utf-8",
                &body,
                head_only,
                &[],
            )
        }
        _ => format_http_response(
            "404 Not Found",
            "application/json; charset=utf-8",
            "{\"error\":\"not found\"}",
            head_only,
            &[],
        ),
    }
}

fn handle_stream(mut stream: TcpStream, snapshot: &ServeSnapshot) {
    let mut buf = [0u8; 4096];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let resp = handle_request_line(snapshot, first_line);
    let _ = stream.write_all(&resp);
    let _ = stream.flush();
}

pub fn run_serve(args: ServeArgs) -> CliResult {
    let snapshot = Arc::new(ServeSnapshot::load_from_dir(
        Path::new(&args.project_dir),
        args.max_level.clone(),
        args.readonly,
    ));
    let bind_addr = format!("{}:{}", args.host, args.port);
    if args.check_only {
        let payload = serde_json::json!({
            "ok": true,
            "bind": bind_addr,
            "readonly": true,
            "max_level": snapshot.max_level,
            "table_count": snapshot.tables.len(),
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }
    let listener = TcpListener::bind(&bind_addr)?;
    eprintln!("dbcanon serve listening on http://{bind_addr} (readonly)");
    for incoming in listener.incoming() {
        let Ok(stream) = incoming else {
            continue;
        };
        let snap = Arc::clone(&snapshot);
        thread::spawn(move || handle_stream(stream, &snap));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> ServeSnapshot {
        ServeSnapshot::from_tables(
            vec![
                ServeTable {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Customer orders".to_string()),
                    columns: vec![
                        "id".to_string(),
                        "user_id".to_string(),
                        "amount".to_string(),
                    ],
                },
                ServeTable {
                    name: "users".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Registered users".to_string()),
                    columns: vec!["id".to_string(), "email".to_string()],
                },
            ],
            "L2".to_string(),
            true,
        )
    }

    #[test]
    fn serve_handles_get_head_search_and_405() {
        let snap = sample_snapshot();

        let health =
            String::from_utf8(handle_request_line(&snap, "GET /api/health HTTP/1.1")).unwrap();
        assert!(health.starts_with("HTTP/1.1 200 OK"));
        assert!(health.contains("\"table_count\":2"));

        let head =
            String::from_utf8(handle_request_line(&snap, "HEAD /api/tables HTTP/1.1")).unwrap();
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert!(head.ends_with("\r\n\r\n"));

        let search = String::from_utf8(handle_request_line(
            &snap,
            "GET /api/search?q=amount HTTP/1.1",
        ))
        .unwrap();
        assert!(search.starts_with("HTTP/1.1 200 OK"));
        assert!(search.contains("\"count\":1"));
        assert!(search.contains("\"orders\""));

        let post =
            String::from_utf8(handle_request_line(&snap, "POST /api/tables HTTP/1.1")).unwrap();
        assert!(post.starts_with("HTTP/1.1 405 Method Not Allowed"));
        assert!(post.contains("Allow: GET, HEAD"));

        let delete =
            String::from_utf8(handle_request_line(&snap, "DELETE /api/tables HTTP/1.1")).unwrap();
        assert!(delete.starts_with("HTTP/1.1 405 Method Not Allowed"));

        let missing = String::from_utf8(handle_request_line(&snap, "GET /nope HTTP/1.1")).unwrap();
        assert!(missing.starts_with("HTTP/1.1 404 Not Found"));
    }
}
