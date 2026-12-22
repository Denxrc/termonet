use super::*;
use std::io::Write;
use std::net::{TcpListener, TcpStream};

#[test]
fn test_http_transport_rejects_insecure_url() {
    let transport = HttpTransport::new();
    let res = transport.fetch_text("http://example.com/registry.toml", MAX_MANIFEST_BYTES);
    assert!(res.is_err());
    let err = res.unwrap_err().to_string();
    assert!(err.contains("HTTPS"), "Unexpected error: {err}");
}

#[test]
fn test_http_transport_rejects_oversized_payload() {
    let transport = HttpTransport::new();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test listener");
    let addr = listener.local_addr().unwrap();

    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req_buf = [0u8; 512];
            let _ = stream.read(&mut req_buf);
            let body = "A".repeat(256);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let url = format!("http://{}/registry.toml", addr);
    let oversized = transport.fetch_text(&url, 128);
    let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(100));
    let _ = handle.join();

    assert!(oversized.is_err());
    let err_msg = oversized.unwrap_err().to_string();
    assert!(
        err_msg.contains("exceeds maximum allowed size"),
        "Unexpected error message: {err_msg}"
    );
}

#[test]
fn test_http_transport_reads_valid_payload() {
    let transport = HttpTransport::new();
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test listener");
    let addr = listener.local_addr().unwrap();

    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req_buf = [0u8; 512];
            let _ = stream.read(&mut req_buf);
            let body = "schema_version = 1\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let url = format!("http://{}/registry.toml", addr);
    let body = transport.fetch_text(&url, 1024).unwrap();
    let _ = handle.join();
    assert_eq!(body, "schema_version = 1\n");
}

#[test]
fn test_stress_http_transport_userinfo_bypass_and_non_utf8() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = std::thread::spawn(move || {
        for idx in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                if idx == 0 {
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nhello",
                    );
                } else {
                    let mut resp =
                        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"
                            .to_vec();
                    resp.extend_from_slice(&[0xff, 0xfe, 0xfd, 0xfc]);
                    let _ = stream.write_all(&resp);
                }
            }
        }
    });

    let transport = HttpTransport::new();

    // Userinfo trick http://localhost:@127.0.0.1:<port> must be rejected as non-localhost authority
    let userinfo_url = format!("http://localhost:@127.0.0.1:{}/registry.toml", addr.port());
    let bypass_res = transport.fetch_text(&userinfo_url, MAX_MANIFEST_BYTES);
    assert!(
        bypass_res.is_err(),
        "HttpTransport must reject userinfo SSRF bypass URL: {bypass_res:?}"
    );

    // Non-UTF-8 payload from localhost must error cleanly
    let bad_utf8_url = format!("http://{addr}/bad_utf8");
    assert!(
        transport
            .fetch_text(&bad_utf8_url, MAX_ASSET_BYTES)
            .is_err()
    );

    let _ = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(50));
    let _ = server.join();
}

#[test]
fn test_error_redacts_userinfo_and_query_tokens() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener); // unused port refuses connection immediately

    let transport = HttpTransport::new();
    let bad_scheme = "http://user:secret_tok@example.invalid/reg.toml?token=abc#frag";
    let err1 = transport
        .fetch_text(bad_scheme, MAX_MANIFEST_BYTES)
        .unwrap_err()
        .to_string();
    assert!(!err1.contains("secret_tok"), "Leaked password: {err1}");
    assert!(!err1.contains("token=abc"), "Leaked query: {err1}");

    let conn_fail = format!(
        "https://secret_tok@127.0.0.1:{}/reg.toml?token=abc#frag",
        addr.port()
    );
    let err2 = transport
        .fetch_text(&conn_fail, MAX_MANIFEST_BYTES)
        .unwrap_err()
        .to_string();
    assert!(!err2.contains("secret_tok"), "Leaked userinfo: {err2}");
    assert!(!err2.contains("token=abc"), "Leaked query: {err2}");
}

#[test]
fn test_rejects_port_zero_and_empty_body() {
    let transport = HttpTransport::new();
    assert!(
        transport
            .fetch_text("http://127.0.0.1:0/reg.toml", MAX_MANIFEST_BYTES)
            .is_err()
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 512];
            let _ = stream.read(&mut buf);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n   ");
        }
    });
    let url = format!("http://{addr}/empty.toml");
    let res = transport.fetch_text(&url, MAX_ASSET_BYTES);
    let _ = server.join();
    assert!(res.is_err(), "Whitespace-only payload must fail: {res:?}");
}

#[test]
fn test_case_insensitive_http_scheme_and_redirect_guard() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for idx in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                if idx == 0 {
                    let body = "schema_version = 1\n";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 302 Found\r\nLocation: http://evil.example/reg.toml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        }
    });

    let transport = HttpTransport::new();
    let upper_url = format!("HTTP://127.0.0.1:{}/registry.toml", addr.port());
    let ok_body = transport
        .fetch_text(&upper_url, MAX_MANIFEST_BYTES)
        .unwrap();
    assert_eq!(ok_body, "schema_version = 1\n");

    let redir_url = format!("http://{addr}/redirect");
    let redir_res = transport.fetch_text(&redir_url, MAX_MANIFEST_BYTES);
    let _ = server.join();
    assert!(
        redir_res.is_err(),
        "Redirect to insecure http:// must be blocked: {redir_res:?}"
    );
}
