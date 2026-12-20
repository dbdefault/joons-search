//! JOONS 3.0 `joons-search` MCP stdio server.
//! Pass-through wrapper plus search.guide manual: no ranking, filtering, merging, or auto-failover in code; the AI routes per the guide.

mod http;
mod json;
mod tools;

use std::io::{self, BufRead, Write};

use json::{Json, obj};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match json::parse(trimmed) {
            Ok(req) => handle_request(&req),
            Err(err) => Some(jsonrpc_error(
                Json::Null,
                -32700,
                &format!("parse error: {err}"),
            )),
        };
        if let Some(resp) = response {
            let _ = writeln!(out, "{resp}");
            let _ = out.flush();
        }
    }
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
                Ok(payload) => jsonrpc_ok(resp_id, tool_result(payload)),
                Err(err) => jsonrpc_error(resp_id, -32602, &err),
            }
        }
        other => jsonrpc_error(resp_id, -32601, &format!("method not found: {other}")),
    };
    Some(msg)
}

fn tool_result(payload: Json) -> Json {
    let content = Json::Array(vec![obj([
        ("type", Json::String("text".into())),
        ("text", Json::String(payload.to_string())),
    ])]);
    if payload.get("probe") == Some(&Json::Bool(true)) {
        obj([("content", content), ("structuredContent", payload)])
    } else {
        obj([("content", content)])
    }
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
    fn probe_result_includes_matching_structured_content() {
        let payload = obj([
            ("ok", Json::Bool(true)),
            ("probe", Json::Bool(true)),
            ("tool", Json::String("search.perq".into())),
        ]);
        let result = tool_result(payload.clone());
        assert_eq!(result.get("structuredContent"), Some(&payload));
        let Some(Json::Array(content)) = result.get("content") else {
            panic!("content must be an array");
        };
        let text = content[0].get("text").and_then(Json::as_str).unwrap();
        assert_eq!(json::parse(text).unwrap(), payload);
        assert!(
            tool_result(obj([("ok", Json::Bool(true))]))
                .get("structuredContent")
                .is_none()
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
    fn lists_all_18_tools_with_explicit_names() {
        let list = tools::list_tools();
        let Json::Array(items) = list else {
            panic!("tools list must be an array");
        };
        assert_eq!(items.len(), 18);
        let names: Vec<&str> = items
            .iter()
            .filter_map(|t| t.get("name").and_then(Json::as_str))
            .collect();
        for expected in [
            "search.guide",
            "search.perq",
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
            "cn.wechat",
            "watch.changedetection",
            "archive.archivebox",
            "media.ytdlp",
            "download.aria2",
            "download.gallery_dl",
        ] {
            assert!(names.contains(&expected), "missing tool: {expected}");
        }
    }

    #[test]
    fn rejects_invalid_global_region_without_fallback() {
        let args = obj([
            ("query", Json::String("rust".into())),
            ("region", Json::String("tokyo".into())),
        ]);
        let err = tools::call_tool("search.searxng_global", &args).unwrap_err();
        assert!(err.contains("no auto-fallback"));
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
