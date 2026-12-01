use super::*;
use crate::Tool;
use serde_json::{Value, json};
use std::io::{Read, Write};

fn server(body: Value) -> (String, std::thread::JoinHandle<(String, Value)>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}/custom/v1/", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        let (headers, start, length) = loop {
            let n = stream.read(&mut buffer).unwrap();
            assert_ne!(n, 0);
            bytes.extend_from_slice(&buffer[..n]);
            if let Some(index) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8(bytes[..index].to_vec()).unwrap();
                let length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap();
                break (headers, index + 4, length);
            }
        };
        while bytes.len() < start + length {
            let n = stream.read(&mut buffer).unwrap();
            assert_ne!(n, 0);
            bytes.extend_from_slice(&buffer[..n]);
        }
        let request = serde_json::from_slice(&bytes[start..start + length]).unwrap();
        let body = body.to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        (headers, request)
    });
    (base_url, handle)
}

#[tokio::test]
async fn compatible_servers_support_optional_auth_and_tool_calls() {
    for key in [None, Some("secret-key")] {
        let (url, handle) = server(json!({
            "id": "chat_test", "model": "custom-model",
            "choices": [{"message": {
                "role": "assistant", "content": null,
                "tool_calls": [{"id": "call_1", "type": "function", "function": {
                    "name": "read_file", "arguments": "{\"path\":\"README.md\"}"
                }}]
            }, "finish_reason": "tool_calls"}]
        }));
        let mut provider = OpenAI::compatible(&url, key).unwrap();
        provider.client = reqwest::Client::builder().no_proxy().build().unwrap();
        let response = provider
            .generate(
                GenerateRequest::new("custom-model", "Read the README").with_tools([Tool::new(
                    "read_file",
                    "Read a file",
                    json!({"type": "object", "properties": {"path": {"type": "string"}}}),
                )]),
            )
            .await
            .unwrap();
        assert_eq!(response.tool_calls[0].name, "read_file");
        assert_eq!(response.tool_calls[0].arguments, "{\"path\":\"README.md\"}");
        let (headers, body) = handle.join().unwrap();
        assert!(headers.starts_with("POST /custom/v1/chat/completions HTTP/1.1"));
        if key.is_some() {
            assert!(
                headers
                    .to_lowercase()
                    .contains("authorization: bearer secret-key")
            );
        } else {
            assert!(!headers.to_lowercase().contains("authorization:"));
        }
        assert_eq!(body["model"], "custom-model");
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        assert!(body.get("messages").is_some());
        assert!(body.get("input").is_none());
    }
}

#[tokio::test]
async fn compatible_server_text_generation() {
    let (url, handle) = server(
        json!({"id": "chat_test", "model": "custom-model", "choices": [
            {"message": {"role": "assistant", "content": "hello"}, "finish_reason": "stop"}
        ]}),
    );
    let mut provider = OpenAI::compatible(url.trim_end_matches('/'), None).unwrap();
    provider.client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        provider
            .generate(GenerateRequest::new("custom-model", "hi"))
            .await
            .unwrap()
            .text,
        "hello"
    );
    assert!(
        handle
            .join()
            .unwrap()
            .0
            .starts_with("POST /custom/v1/chat/completions HTTP/1.1")
    );
}

#[test]
fn compatible_settings_reject_invalid_urls_and_credentials() {
    for url in [
        "invalid",
        "file:///private",
        "https://user:secret@example.com/v1",
        "https://example.com/v1?key=secret",
    ] {
        assert!(OpenAI::compatible(url, None).is_err());
    }
    assert!(OpenAI::compatible("http://localhost:8000/v1", Some("")).is_err());
    assert!(OpenAI::compatible("http://localhost:8000/v1", Some("secret\nheader")).is_err());
}
