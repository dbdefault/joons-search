//! A workstation can opt into a single public HTML read, followed by offline
//! extraction from stdin. No SSH, exit attestation, retry or alternate provider.
use super::{background_sync, cli_io, expect_body, req_str};
use crate::json::Json;
use serde_json::json;
use std::env;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const CONFIG: &str = "LOCAL_EXTRACT_CONFIG";

fn eligible(args: &Json, china: bool) -> bool {
    !china
        && args["target_region"] != "china"
        && args["egress_require"].as_str().unwrap_or("auto") == "auto"
        && args["url"]
            .as_str()
            .and_then(|u| url::Url::parse(u).ok())
            .is_some_and(|url| {
                let path = url.path().to_ascii_lowercase();
                ![".pdf", ".xml", ".xml.gz", ".gz"]
                    .iter()
                    .any(|suffix| path.ends_with(suffix))
            })
}

// None keeps the existing, checked server route. An explicit local request
// must never send the URL elsewhere when a prerequisite is missing.
pub(super) fn select(
    args: &Json,
    route: &str,
    china: bool,
    budget: Duration,
) -> Result<Option<Json>, String> {
    let explicit = route == "local";
    if !explicit && route != "auto" {
        return Ok(None);
    }
    if !eligible(args, china) {
        if explicit {
            return Err("local needs a public global HTML article and no required exit".into());
        }
        return Ok(None);
    }
    let started = Instant::now();
    let path = env::home_dir().map(|p| p.join(".config/joons-search/local.json"));
    let config = match path.as_deref().map(std::fs::read) {
        None if !explicit => return Ok(None),
        Some(Err(e)) if !explicit && e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Some(Ok(bytes)) => serde_json::from_slice::<Json>(&bytes)
            .ok()
            .filter(Json::is_object),
        _ => None,
    };
    if !explicit && let Some(cfg) = &config {
        match cfg.get("local_extract") {
            None | Some(Json::Bool(false)) => return Ok(None),
            Some(Json::Bool(true)) => (),
            _ => {
                return Ok(Some(envelope(
                    args,
                    started,
                    failure(CONFIG, "LOCAL_CONFIG"),
                )));
            }
        }
    }
    let node = config
        .as_ref()
        .and_then(|cfg| cfg["node"].as_str())
        .map(Path::new)
        .filter(|p| p.is_absolute());
    let timeout = env::var("JOONS_SEARCH_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(30);
    let deadline = budget.min(Duration::from_secs(timeout));
    let out = match node {
        None => {
            let mut failed = failure(CONFIG, "LOCAL_CONFIG");
            failed["detail"] = json!(if config.is_none() {
                "local.json is missing or unreadable; set an absolute Node executable path and a working Trafilatura CLI"
            } else {
                "local.json needs an absolute Node executable path"
            });
            failed
        }
        Some(node) => extract(node, req_str(args, "url")?, started, deadline)?,
    };
    Ok(Some(envelope(args, started, out)))
}

fn envelope(args: &Json, started: Instant, mut out: Json) -> Json {
    let elapsed = started.elapsed().as_millis();
    out["requested_route"] = json!(args["route"].as_str().unwrap_or("auto"));
    out["requested_target_region"] = json!(args["target_region"].as_str().unwrap_or("auto"));
    out["target_region"] = json!("global");
    out["actual_host"] = json!("local");
    out["engine"] = json!("trafilatura");
    out["exit"] = Json::Null;
    out["partial"] = json!(false);
    out["elapsed_ms"] = json!(elapsed);
    out["fallback_used"] = json!(false);
    out["attempts"] = json!([{
        "attempt":1, "requested_host":"local","actual_host":"local","engine":"trafilatura",
        "exit":null, "elapsed_ms":elapsed, "fallback":false, "partial":false,
        "transport_stage":out["transport_stage"], "error_code":out["error_code"],
        "http_status":out["http_status"], "ok":out["ok"]
    }]);
    out
}

fn failure(code: &str, stage: &str) -> Json {
    json!({"ok":false,"error_code":code,"transport_stage":stage})
}

fn isolated(program: &Path) -> Command {
    let mut cmd = background_sync(program);
    cmd.env_clear().envs(
        [
            "HOME",
            "PATH",
            "TMP",
            "TEMP",
            "TMPDIR",
            "SystemRoot",
            "WINDIR",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "LANG",
            "XDG_CACHE_HOME",
        ]
        .into_iter()
        .filter_map(|k| env::var_os(k).map(|v| (k, v))),
    );
    cmd
}

fn public_error(value: &Json) -> &'static str {
    const ALLOWED: &[&str] = &[
        "BLOCKED_URL",
        "DNS_FAILED",
        "REDIRECT",
        "ACCESS_RESTRICTED",
        "RATE_LIMITED",
        "HTTP_404",
        "HTTP_410",
        "UPSTREAM_ERROR",
        "UNSUPPORTED_MEDIA_TYPE",
        "RESPONSE_TOO_LARGE",
        "EMPTY_RESPONSE",
    ];
    ALLOWED
        .iter()
        .copied()
        .find(|code| value == *code)
        .unwrap_or("FETCH_FAILED")
}

fn code_for(err: std::io::Error, unavailable: &'static str) -> &'static str {
    if err.kind() == std::io::ErrorKind::TimedOut {
        "TIMEOUT"
    } else {
        unavailable
    }
}

fn extract(node: &Path, url: &str, start: Instant, budget: Duration) -> Result<Json, String> {
    let remaining = || budget.saturating_sub(start.elapsed());
    let extractor = env::var_os("TRAFILATURA_BIN").unwrap_or_else(|| "trafilatura".into());
    let bin = Path::new(&extractor);
    if extractor.is_empty() || (bin.is_absolute() && !bin.is_file()) {
        let mut failed = failure("LOCAL_EXTRACTOR_UNAVAILABLE", "LOCAL_CONFIG");
        failed["detail"] =
            json!("Trafilatura CLI is missing or TRAFILATURA_BIN is not a usable executable");
        return Ok(failed);
    }
    let mut fetch = isolated(node);
    fetch.args(["-e", include_str!("../local-extract.cjs")]);
    let input = json!({"url":url}).to_string().into_bytes();
    let page = match cli_io(&mut fetch, remaining(), Some(input)) {
        Err(e) => {
            return Ok(failure(
                code_for(e, "LOCAL_FETCH_UNAVAILABLE"),
                "LOCAL_FETCH",
            ));
        }
        Ok(out) if out.status.success() => {
            serde_json::from_slice::<Json>(&out.stdout).unwrap_or(Json::Null)
        }
        Ok(_) => Json::Null,
    };
    let status = page["status"].as_u64().filter(|s| (100..=599).contains(s));
    let Some(html) = page["html"].as_str().filter(|s| {
        page["ok"] == true && status == Some(200) && !s.is_empty() && s.len() <= 8_000_000
    }) else {
        let code = public_error(&page["error"]);
        let mut err = failure(code, "LOCAL_FETCH");
        err["http_status"] = json!(status);
        return Ok(err);
    };
    let mut cmd = isolated(bin);
    cmd.arg("--markdown")
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    let mut result = match cli_io(&mut cmd, remaining(), Some(html.as_bytes().to_vec())) {
        Err(e) => failure(code_for(e, "LOCAL_EXTRACTOR_UNAVAILABLE"), "LOCAL_EXTRACT"),
        Ok(out) if out.status.success() && out.stdout.len() <= 4_000_000 => {
            expect_body(json!({"ok":true, "transport_stage":"LOCAL_EXTRACT",
                "raw_body":String::from_utf8_lossy(&out.stdout)}))?
        }
        Ok(out) if out.status.success() => failure("RESPONSE_TOO_LARGE", "LOCAL_EXTRACT"),
        Ok(_) => failure("EXTRACT_FAILED", "LOCAL_EXTRACT"),
    };
    result["http_status"] = json!(status);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_is_exclusive_to_extraction() {
        let route = |search| {
            super::super::route_tool(search)["inputSchema"]["properties"]["route"]["enum"].clone()
        };
        assert!(!route(true).as_array().unwrap().contains(&json!("local")));
        assert!(route(false).as_array().unwrap().contains(&json!("local")));
    }

    #[test]
    fn checked_server_routes_never_select_workstation_mode() {
        let a = json!({"url":"https://news.example.org/article"});
        assert!(eligible(&a, false));
        for route in ["seattle", "frankfurt", "cn_shanghai", "shanghai"] {
            assert!(select(&a, route, false, Duration::ZERO).unwrap().is_none());
        }
        for item in [
            json!({"url":"https://news.example.org/article.PDF?x=1"}),
            json!({"url":"https://news.example.org/sitemap.XML.gz"}),
            json!({"url":"https://news.example.org/article","egress_require":"global"}),
            json!({"url":"https://news.example.org/article","target_region":"china"}),
        ] {
            assert!(
                select(&item, "auto", false, Duration::ZERO)
                    .unwrap()
                    .is_none()
            );
            assert!(select(&item, "local", false, Duration::ZERO).is_err());
        }
        assert!(select(&a, "local", true, Duration::ZERO).is_err());
    }

    #[test]
    fn local_error_output_never_echoes_arbitrary_messages() {
        assert_eq!(public_error(&json!("BLOCKED_URL")), "BLOCKED_URL");
        assert_eq!(public_error(&json!("HTTP_410")), "HTTP_410");
        for message in [
            Json::Null,
            json!("DNS_FAILED with context"),
            json!(["HTTP_404"]),
        ] {
            assert_eq!(public_error(&message), "FETCH_FAILED");
        }
    }

    #[test]
    fn local_reports_one_attempt_with_no_claim_of_an_exit() {
        let result = envelope(
            &json!({"route":"local"}),
            Instant::now(),
            failure("TIMEOUT", "LOCAL_EXTRACT"),
        );
        assert_eq!(result["attempts"].as_array().unwrap().len(), 1);
        assert_eq!(result["attempts"][0]["error_code"], "TIMEOUT");
        assert!(result["exit"].is_null());
        assert_eq!(result["actual_host"], "local");
        assert_eq!(result["fallback_used"], false);
    }

    #[test]
    fn expired_budget_does_not_launch_a_child() {
        let mut unconfigured = isolated(Path::new("joons-absent-test-command"));
        let err = cli_io(&mut unconfigured, Duration::ZERO, Some(Vec::new())).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    }
}
