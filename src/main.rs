//! JOONS 3.0 `joons-search` MCP stdio server.
//! Named engines are pass-throughs. Routed calls keep per-attempt evidence.

mod http;
mod json;
mod tools;

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use json::{Json, obj};

fn write_response(out: &Arc<Mutex<io::BufWriter<io::Stdout>>>, resp: &Json) {
    if let Ok(mut w) = out.lock() {
        let _ = writeln!(w, "{resp}");
        let _ = w.flush();
    }
}

fn main() {
    let stdin = io::stdin();
    let out = Arc::new(Mutex::new(io::BufWriter::new(io::stdout())));
    let (tx, rx) = mpsc::channel::<Json>();
    let worker_out = Arc::clone(&out);
    let worker = thread::spawn(move || {
        for req in rx {
            if let Some(resp) = handle_request(&req) {
                write_response(&worker_out, &resp);
            }
        }
    });

    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match json::parse(trimmed) {
            Ok(req) => {
                let method = req.get("method").and_then(Json::as_str).unwrap_or("");
                if method == "tools/call" && req.get("id").is_some() {
                    if tx.send(req).is_err() {
                        break;
                    }
                } else if let Some(resp) = handle_request(&req) {
                    write_response(&out, &resp);
                }
            }
            Err(err) => {
                let resp = jsonrpc_error(Json::Null, -32700, &format!("parse error: {err}"));
                write_response(&out, &resp);
            }
        }
    }
    drop(tx);
    let _ = worker.join();
}

fn handle_request(req: &Json) -> Option<Json> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Json::as_str).unwrap_or("");
    let params = req.get("params");

    // Notifications (no id) require no response.
    let resp_id = id?;

    let msg = match method {
        "initialize" => jsonrpc_ok(
            resp_id,
            obj([
                ("protocolVersion", Json::String("2024-11-05".into())),
                ("capabilities", obj([("tools", obj([]))])),
                (
                    "serverInfo",
                    obj([
                        ("name", Json::String("joons-search".into())),
                        ("version", Json::String(env!("CARGO_PKG_VERSION").into())),
                    ]),
                ),
            ]),
        ),
        "ping" => jsonrpc_ok(resp_id, obj([])),
        "tools/list" => jsonrpc_ok(resp_id, obj([("tools", tools::list_tools())])),
        "tools/call" => {
            let Some(p) = params else {
                return Some(jsonrpc_error(resp_id, -32602, "missing params"));
            };
            let Some(name) = p.get("name").and_then(Json::as_str) else {
                return Some(jsonrpc_error(resp_id, -32602, "missing tool name"));
            };
            let empty = obj([]);
            let args = p.get("arguments").unwrap_or(&empty);
            match tools::call_tool(name, args) {
                Ok(payload) => jsonrpc_ok(resp_id, tool_result(name, payload)),
                Err(err) => jsonrpc_error(resp_id, -32602, &err),
            }
        }
        other => jsonrpc_error(resp_id, -32601, &format!("method not found: {other}")),
    };
    Some(msg)
}

fn tool_result(name: &str, mut payload: Json) -> Json {
    let extract = name == "fetch.extract";
    if extract && let Some(text) = payload["raw_body"].as_str() {
        let scope = match payload["extraction"]["format"].as_str() {
            Some("photo") => "photo_caption",
            Some("article") => "article_text",
            _ => "extracted_text",
        };
        let mut coverage = serde_json::json!({
            "scope":scope,
            "text_codepoints":text.chars().count(),
            "text_utf16_units":text.encode_utf16().count(),
            "text_utf8_bytes":text.len(),
            "image_text_verified":false
        });
        if matches!(scope, "photo_caption" | "article_text")
            && let Some(units) = payload["extraction"]["article_chars"].as_u64()
        {
            coverage["html_utf16_units"] = units.into();
        }
        payload["coverage"] = coverage;
    }
    let content = Json::Array(vec![obj([
        ("type", Json::String("text".into())),
        ("text", Json::String(payload.to_string())),
    ])]);
    let failed = payload["ok"] == false;
    let _ = (extract, name);
    obj([
        ("content", content),
        ("structuredContent", payload),
        ("isError", Json::Bool(failed)),
    ])
}

fn jsonrpc_ok(id: Json, result: Json) -> Json {
    obj([
        ("jsonrpc", Json::String("2.0".into())),
        ("id", id),
        ("result", result),
    ])
}

fn jsonrpc_error(id: Json, code: i32, message: &str) -> Json {
    obj([
        ("jsonrpc", Json::String("2.0".into())),
        ("id", id),
        (
            "error",
            obj([
                ("code", Json::from(code)),
                ("message", Json::String(message.into())),
            ]),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_photo_contract() {
        let result = tool_result(
            "fetch.extract",
            serde_json::json!({
              "ok":true,"engine":"direct:wechat","raw_body":"한📷","partial":false,
              "returned_chars":3,"extraction":{"format":"photo","article_chars":1146,"root_found":false}
            }),
        );
        let v = &result["structuredContent"];
        assert_eq!(v["raw_body"], "한📷");
        assert_eq!(v["coverage"]["text_codepoints"], 2);
        assert_eq!(v["coverage"]["text_utf16_units"], 3);
        assert_eq!(v["coverage"]["text_utf8_bytes"], 7);
        assert_eq!(v["coverage"]["html_utf16_units"], 1146);
        assert_eq!(v["coverage"]["scope"], "photo_caption");
        assert_eq!(v["coverage"]["image_text_verified"], false);
        assert_eq!(result["isError"], false);
        assert_eq!(
            json::parse(result["content"][0]["text"].as_str().unwrap()).unwrap(),
            *v
        );
    }

    #[test]
    fn partial_article_keeps_status_and_full_string() {
        let text = "文".repeat(30000);
        let result = tool_result(
            "fetch.extract",
            serde_json::json!({"ok":true,"raw_body":text,
        "partial":true,"extraction":{"format":"article","article_chars":34000}}),
        );
        let v = &result["structuredContent"];
        assert_eq!(v["raw_body"], text);
        assert_eq!(v["partial"], true);
        assert_eq!(v["coverage"]["scope"], "article_text");
        assert_eq!(
            json::parse(result["content"][0]["text"].as_str().unwrap()).unwrap(),
            *v
        );
    }

    #[test]
    fn extraction_failure_preserves_evidence() {
        let payload = serde_json::json!({"ok":false,"error_code":"TOO_LARGE","attempts":[{"stage":"download"}]});
        let result = tool_result("fetch.extract", payload.clone());
        assert_eq!(result["structuredContent"], payload);
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(json::parse(text).unwrap(), payload);
    }

    #[test]
    fn probe_result_includes_matching_structured_content() {
        let payload = obj([
            ("ok", Json::Bool(true)),
            ("probe", Json::Bool(true)),
            ("tool", Json::String("search.perq".into())),
        ]);
        let result = tool_result("search.web", payload.clone());
        assert_eq!(result.get("structuredContent"), Some(&payload));
        let Some(Json::Array(content)) = result.get("content") else {
            panic!("content must be an array");
        };
        let text = content[0].get("text").and_then(Json::as_str).unwrap();
        assert_eq!(json::parse(text).unwrap(), payload);
        assert_eq!(
            tool_result("search.web", obj([("ok", Json::Bool(true))])).get("structuredContent"),
            Some(&obj([("ok", Json::Bool(true))]))
        );
    }

    #[test]
    fn contract_arguments_satisfy_listed_required_fields() {
        let contract = json::parse(include_str!("../search.contract.json")).unwrap();
        let Some(Json::Array(cases)) = contract.get("contracts") else {
            panic!("contracts must be an array");
        };
        let Json::Array(tools) = tools::list_tools() else {
            panic!("tools must be an array");
        };
        for case in cases {
            let name = case.get("tool").and_then(Json::as_str).unwrap();
            let tool = tools
                .iter()
                .find(|tool| tool.get("name").and_then(Json::as_str) == Some(name))
                .unwrap();
            let schema = tool.get("inputSchema").unwrap();
            let args = case.get("arguments").and_then(Json::as_object).unwrap();
            if case.get("metadata_only") == Some(&Json::Bool(true)) {
                assert!(
                    args.is_empty(),
                    "{name}: metadata-only arguments must be empty"
                );
                assert_eq!(
                    case.get("schema"),
                    Some(schema),
                    "{name}: metadata schema mismatch"
                );
                continue;
            }
            if let Some(Json::Array(required)) = schema.get("required") {
                for field in required {
                    let field = field.as_str().unwrap();
                    let value = args
                        .get(field)
                        .unwrap_or_else(|| panic!("{name}: missing {field}"));
                    let property = schema.get("properties").and_then(|p| p.get(field)).unwrap();
                    match property.get("type").and_then(Json::as_str) {
                        Some("string") => assert!(
                            matches!(value, Json::String(s) if !s.is_empty()),
                            "{name}.{field}"
                        ),
                        Some("integer") => assert!(value.is_i64(), "{name}.{field}"),
                        other => panic!("{name}.{field}: unsupported required type {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn lists_all_26_tools_with_explicit_names() {
        let list = tools::list_tools();
        let Json::Array(items) = list else {
            panic!("tools list must be an array");
        };
        assert_eq!(items.len(), 28);
        let names: Vec<&str> = items
            .iter()
            .filter_map(|t| t.get("name").and_then(Json::as_str))
            .collect();
        for expected in [
            "search.guide",
            "fetch.extract",
            "search.web",
            "search.perq",
            "search.semantic_scholar",
            "search.openalex",
            "search.crossref",
            "search.apify_credits",
            "search.apify",
            "search.apify_result",
            "search.searxng_cn",
            "search.searxng_global",
            "search.openserp",
            "search.one_search",
            "fetch.trafilatura",
            "fetch.firecrawl",
            "fetch.jina",
            "fetch.crawl4ai",
            "fetch.scrapling",
            "feed.rsshub",
            "feed.horizon",
            "cn.wechat",
            "watch.changedetection",
            "archive.archivebox",
            "media.ytdlp",
            "download.aria2",
            "download.gallery_dl",
            "download.bolttorrent",
        ] {
            assert!(names.contains(&expected), "missing tool: {expected}");
        }
    }

    #[test]
    fn rejects_invalid_global_region_without_fallback() {
        let args = obj([
            ("query", Json::String("rust".into())),
            ("region", Json::String("unknown-region".into())),
        ]);
        let err = tools::call_tool("search.searxng_global", &args).unwrap();
        assert_eq!(err["ok"], false);
        assert_eq!(err["error_code"], "INVALID_ARGUMENT");
        assert_eq!(err["argument"], "region");
    }

    #[test]
    fn json_roundtrip_and_url_encode_cjk() {
        let raw = r#"{"q":"상하이 搜索","ok":true,"n":42}"#;
        let parsed = json::parse(raw).unwrap();
        assert_eq!(parsed.get("q").and_then(Json::as_str), Some("상하이 搜索"));
        let encoded = json::url_encode("상하이 搜索");
        assert!(encoded.contains('%'));
        assert!(!encoded.contains(' '));
    }

    #[test]
    fn initialize_and_tools_list_over_jsonrpc() {
        let init_req = json::parse(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#).unwrap();
        let resp = handle_request(&init_req).unwrap();
        assert_eq!(
            resp.get("result")
                .and_then(|r| r.get("serverInfo"))
                .and_then(|s| s.get("name"))
                .and_then(Json::as_str),
            Some("joons-search")
        );
    }

    #[test]
    fn unreachable_upstream_reports_failure_explicitly() {
        unsafe {
            std::env::set_var("SEARXNG_CN_URL", "http://127.0.0.1:1");
        }
        let args = obj([("query", Json::String("test".into()))]);
        let res = tools::call_tool("search.searxng_cn", &args).unwrap();
        assert_eq!(res.get("ok"), Some(&Json::Bool(false)));
        assert!(res.get("error").is_some() || res.get("http_status").is_some());
    }
}
