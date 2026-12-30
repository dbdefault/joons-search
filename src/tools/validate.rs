//! Input checks for named upstream tools. Unknown values are rejected with
//! the argument name and the allowed list; they are never replaced by defaults.

use super::Json;
use serde_json::json;

pub(super) const SEARX_CATEGORIES: &[&str] = &[
    "general",
    "news",
    "images",
    "videos",
    "music",
    "files",
    "it",
    "science",
    "social media",
    "map",
];

pub(super) const SEARX_CN_ENGINES: &[&str] = &[
    "baidu",
    "sogou",
    "quark",
    "360search",
    "bing",
    "google",
    "duckduckgo",
    "naver",
    "yandex",
    "sogou wechat",
    "baidu kaifa",
];

pub(super) const SEARX_GLOBAL_ENGINES: &[&str] = &[
    "google",
    "bing",
    "duckduckgo",
    "google cse",
    "yahoo",
    "wikipedia",
    "baidu",
    "sogou",
    "quark",
    "360search",
    "naver",
    "yandex",
];

pub(super) const TIME_RANGES: &[&str] = &["day", "week", "month", "year"];
pub(super) const RSSHUB_FORMATS: &[&str] = &["rss", "atom", "json"];
pub(super) const JINA_ACCEPT: &[&str] = &["text/plain", "application/json"];
pub(super) const OPENSERP_ENGINES: &[&str] = &[
    "google",
    "bing",
    "yandex",
    "baidu",
    "duckduckgo",
    "ecosia",
    "mega",
];
pub(super) const PERQ_SORTS: &[&str] = &[
    "relevance",
    "popular",
    "votes",
    "newest",
    "verified",
    "value",
    "az",
];
pub(super) const PERQ_AUDIENCES: &[&str] = &["startup", "student", "anyone", "members"];
pub(super) const PERQ_STATUSES: &[&str] = &["live", "closed", "all"];
pub(super) const PERQ_CATEGORIES: &[&str] = &[
    "agents-automation",
    "dev-tools",
    "llm-api",
    "cloud-gpu",
    "voice-audio",
    "observability",
    "database-backend",
    "image-video",
    "vector-db",
    "perk-marketplace",
    "productivity",
    "accelerator",
];
pub(super) const PERQ_TYPES: &[&str] = &[
    "free-tier",
    "startup-program",
    "signup-credit",
    "student-education",
    "marketplace-perk",
    "promo-code",
    "accelerator-perk",
];
pub(super) const BOLTTORRENT_ACTIONS: &[&str] = &[
    "status",
    "list",
    "add",
    "pause",
    "resume",
    "delete",
    "set_limits",
    "preferences",
    "set_save_path",
    "rss_list",
    "rss_add_feed",
    "rss_remove",
    "rss_rules",
];
pub(super) const ARIA2_METHODS: &[&str] = &[
    "aria2.addUri",
    "aria2.addTorrent",
    "aria2.addMetalink",
    "aria2.remove",
    "aria2.forceRemove",
    "aria2.pause",
    "aria2.pauseAll",
    "aria2.forcePause",
    "aria2.forcePauseAll",
    "aria2.unpause",
    "aria2.unpauseAll",
    "aria2.tellStatus",
    "aria2.getUris",
    "aria2.getFiles",
    "aria2.getPeers",
    "aria2.getServers",
    "aria2.tellActive",
    "aria2.tellWaiting",
    "aria2.tellStopped",
    "aria2.changePosition",
    "aria2.changeUri",
    "aria2.getOption",
    "aria2.changeOption",
    "aria2.getGlobalOption",
    "aria2.changeGlobalOption",
    "aria2.getGlobalStat",
    "aria2.purgeDownloadResult",
    "aria2.removeDownloadResult",
    "aria2.getVersion",
    "aria2.getSessionInfo",
    "aria2.shutdown",
    "aria2.forceShutdown",
    "aria2.saveSession",
    "system.listMethods",
    "system.multicall",
];

pub(super) fn invalid(argument: &str, value: &str, allowed: &[&str]) -> Json {
    let mut out = json!({
        "ok": false,
        "error_code": "INVALID_ARGUMENT",
        "argument": argument,
        "allowed": allowed,
    });
    let choices = allowed.join(", ");
    if argument == "action" {
        out["error"] = json!(format!("{argument} must be one of {choices}."));
    } else {
        out["value"] = json!(value);
        out["error"] = json!(format!(
            "{argument} '{value}' is not allowed; use {choices}"
        ));
    }
    out
}

pub(super) fn require_allowed(argument: &str, value: &str, allowed: &[&str]) -> Result<(), Json> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(invalid(argument, value, allowed))
    }
}

pub(super) fn require_csv(argument: &str, value: &str, allowed: &[&str]) -> Result<(), Json> {
    let mut saw = false;
    for token in value.split(',') {
        let token = token.trim();
        if token.is_empty() {
            return Err(invalid(argument, value, allowed));
        }
        saw = true;
        require_allowed(argument, token, allowed)?;
    }
    if saw {
        Ok(())
    } else {
        Err(invalid(argument, value, allowed))
    }
}

pub(super) fn check_searx_filters(args: &Json, engines: &[&str]) -> Result<(), Json> {
    if let Some(value) = args.get("engines").and_then(Json::as_str) {
        require_csv("engines", value, engines)?;
    }
    if let Some(value) = args.get("categories").and_then(Json::as_str) {
        require_csv("categories", value, SEARX_CATEGORIES)?;
    }
    if let Some(value) = args.get("time_range").and_then(Json::as_str) {
        require_allowed("time_range", value, TIME_RANGES)?;
    }
    Ok(())
}

pub(super) fn check_perq_filters(args: &Json) -> Result<(), Json> {
    for (key, allowed) in [
        ("sort", PERQ_SORTS),
        ("audience", PERQ_AUDIENCES),
        ("status", PERQ_STATUSES),
        ("category", PERQ_CATEGORIES),
        ("type", PERQ_TYPES),
    ] {
        if let Some(value) = args.get(key).and_then(Json::as_str) {
            require_allowed(key, value, allowed)?;
        }
    }
    Ok(())
}

pub(super) fn argument_failure(tool: &str, err: &str) -> Json {
    let error_code = if err == "TOKYO_LOCAL_WORKER_REQUIRED" {
        "TOKYO_LOCAL_WORKER_REQUIRED"
    } else if err.contains("TOKYO_NOT_CONFIGURED") {
        "TOKYO_NOT_CONFIGURED"
    } else {
        "INVALID_ARGUMENT"
    };
    json!({
        "ok": false,
        "error_code": error_code,
        "tool": tool,
        "error": err,
        "message": err,
    })
}
