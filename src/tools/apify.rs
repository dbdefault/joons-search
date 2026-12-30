//! Explicit, Free-only Apify jobs. No public credential argument or generic Actor proxy.
use crate::json::Json;
use serde_json::json;

#[cfg(target_os = "linux")]
mod budget;
#[cfg(target_os = "linux")]
mod provider;
#[cfg(all(test, target_os = "linux"))]
mod tests;

const START: &str = "search.apify";
const CREDITS: &str = "search.apify_credits";
const RESULT: &str = "search.apify_result";
const CAP: u64 = 4_500_000; // micro-USD
const GOOGLE: &str = "google";
const INSTAGRAM: &str = "instagram_hashtag";
type Checked<T> = Result<T, &'static str>;

pub(super) fn definition(name: &str) -> Json {
    let id = json!({"type":"string","pattern":"^[A-Za-z0-9_-]{8,64}$",
        "description":"Unique non-secret ID for this job. Reuse it for result lookup, never resubmit a timed-out job."});
    let (description, properties, required) = match name {
        START => (
            "Start one public Apify job on JOONS-SEATTLE only. Uses Free credits with a hard $4.50 monthly JOONS cap. Explicit request only. Check search.apify_credits first. Read results with search.apify_result and the same request_id. Never retry a start.",
            json!({"request_id":id,"source":{"type":"string","enum":[GOOGLE,INSTAGRAM]},
                "query":{"type":"string","minLength":1,"maxLength":200,"description":"Single public search phrase for Google, or one Instagram hashtag. No URLs, credentials or private text."},
                "limit":{"type":"integer","minimum":1,"maximum":10,"default":1,"description":"Instagram posts per hashtag. Google permits one page only."}}),
            json!(["request_id", "source", "query"]),
        ),
        CREDITS => (
            "Read Apify Free credits, billing cycle, JOONS remaining budget and pending reservations on JOONS-SEATTLE only. No Actor run. An unknown balance blocks new jobs. Other hosts return SEATTLE_ONLY.",
            json!({}),
            json!([]),
        ),
        RESULT => (
            "Read one JOONS Apify job by request_id on JOONS-SEATTLE only. This never launches an Actor. A pending job is not a search result. UNKNOWN_REQUEST_ID means this lookup missed; account availability is reported by search.apify_credits. Other hosts return SEATTLE_ONLY.",
            json!({"request_id":id}),
            json!(["request_id"]),
        ),
        _ => unreachable!(),
    };
    super::tool_def(
        name,
        description,
        json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
    )
}

fn valid_request_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        && !id.starts_with("apify_api_")
}

fn validate(name: &str, args: &Json) -> Checked<()> {
    let obj = args.as_object().ok_or("expected an object")?;
    if name == CREDITS {
        return if obj.is_empty() {
            Ok(())
        } else {
            Err("credit lookup accepts no arguments")
        };
    }
    if !args["request_id"].as_str().is_some_and(valid_request_id) {
        return Err("request_id must be 8-64 non-secret letters, digits, underscores or dashes");
    }
    if name == RESULT && obj.len() == 1 {
        return Ok(());
    }
    if name != START
        || obj
            .keys()
            .any(|k| !matches!(k.as_str(), "source" | "query" | "limit" | "request_id"))
    {
        return Err("unexpected Apify argument");
    }
    let q = args["query"].as_str().ok_or("expected a public query")?;
    if q.trim().is_empty()
        || q.chars().count() > 200
        || q.contains("://")
        || q.contains("apify_api_")
        || q.chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("expected a single public search phrase without URLs");
    }
    let limit = match args.get("limit") {
        None => 1,
        Some(n) => n
            .as_u64()
            .filter(|n| (1..=10).contains(n))
            .ok_or("limit must be 1-10")?,
    };
    match args["source"].as_str() {
        Some(GOOGLE) if limit == 1 => Ok(()),
        Some(INSTAGRAM) => {
            let tag = q.strip_prefix('#').unwrap_or(q);
            if tag.is_empty()
                || tag.chars().count() > 64
                || !tag.chars().all(|c| c.is_alphanumeric() || c == '_')
            {
                Err("expected a single public Instagram hashtag")
            } else {
                Ok(())
            }
        }
        _ => Err("use google (one page) or instagram_hashtag"),
    }
}

pub(super) fn call(name: &str, args: &Json, timeout: u64) -> Result<Json, String> {
    validate(name, args)?;
    let mut out = json!({"tool":name, "ok":false, "blocked":true, "free_only":true,
        "monthly_cap_usd":CAP as f64 / 1_000_000.0,"paid_fallback":false,"actor_submitted":false});
    if !cfg!(target_os = "linux")
        || std::env::var("JOONS_SEARCH_LOCAL_HOST").as_deref() != Ok("seattle")
    {
        out["error_code"] = json!("SEATTLE_ONLY");
        out["next_step"] = json!(
            "Call this Apify tool on JOONS-SEATTLE. Other hosts cannot run or inspect Apify jobs."
        );
        return Ok(out);
    }
    #[cfg(target_os = "linux")]
    if let Err(code) = provider::dispatch(name, args, timeout, &mut out) {
        out["ok"] = json!(false);
        out["blocked"] = json!(true);
        out["error_code"] = json!(code);
        if code == "UNKNOWN_REQUEST_ID" {
            out["lookup"] = json!("request");
            out["blocked"] = json!(false);
            if let Some(map) = out.as_object_mut() {
                map.remove("can_start");
            }
            out["next_step"] = json!(
                "This request_id is unknown. Account blocked and can_start are reported by search.apify_credits."
            );
        } else {
            out["can_start"] = json!({"google":false,"instagram_hashtag":false});
        }
        if code == "NOT_CONFIGURED" {
            out["next_step"] = json!(
                "Provision the Seattle Free account credential privately, then call search.apify_credits. Never send credentials in MCP arguments."
            );
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = timeout;
    Ok(out)
}
