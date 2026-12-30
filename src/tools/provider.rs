//! Small provider-specific corrections. Each correction uses a single reply.
use crate::json::Json;
use serde_json::json;

/// Bing may return the first small page even for a nonzero start. The
/// provider supports at most 100 results in one bounded request. Never
/// extract off-page articles just to advance the cursor.
#[derive(Debug, Clone, Copy)]
pub(super) struct BingWindow {
    start: u64,
    count: u64,
    pub(super) prefix: Option<u64>,
}
impl BingWindow {
    pub(super) fn new(engine: &str, args: &Json) -> Option<Self> {
        let start = args["start"].as_u64().unwrap_or(0);
        if engine != "bing" || start == 0 {
            return None;
        }
        let count = args["limit"].as_u64().unwrap_or(10);
        let prefix = start
            .checked_add(count)
            .filter(|&end| end <= 100 && args["extract"].as_u64().unwrap_or(0) == 0);
        Some(Self {
            start,
            count,
            prefix,
        })
    }
    pub(super) fn present(self, mut out: Json) -> Json {
        if out["ok"] != true {
            return out;
        }
        let Some(end) = self.prefix else {
            out["pagination_method"] = json!("upstream_unverified");
            out["pagination_warning"] = json!(
                "Bing may repeat earlier results beyond the single-request window or during extraction. Check URLs before advancing."
            );
            return out;
        };
        let mut body = out["raw_body"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Json>(s).ok())
            .unwrap_or_default();
        let pagination = body["pagination"].clone();
        let Some(rows) = body["results"].as_array_mut() else {
            out["ok"] = json!(false);
            out["error_code"] = json!("INVALID_RESPONSE");
            out["message"] =
                json!("OpenSERP did not return a results array for the requested page.");
            return out;
        };
        let available = rows.len() as u64;
        let view: Vec<_> = rows
            .drain(..)
            .skip(self.start as usize)
            .take(self.count as usize)
            .collect();
        let n = view.len() as u64;
        *rows = view;
        let more =
            n > 0 && (available > end || (n == self.count && pagination["has_more"] == true));
        body["pagination"] = json!({"start":self.start,"has_more":more,"next_start":if more{Some(self.start+n)}else{None}});
        out["pagination_method"] = json!("prefix_slice");
        out["upstream_pagination"] = pagination;
        out["result_count"] = json!(n);
        out["empty"] = json!(n == 0);
        if n < self.count && out["upstream_pagination"]["has_more"] == true {
            out["pagination_warning"] = json!(
                "The provider returned a short prefix. No further cursor can be verified from this reply."
            );
        }
        if n == 0 {
            out["ok"] = json!(false);
            out["error_code"] = json!("NO_RESULTS");
            out["message"] = json!("No rows were available at the requested start.");
        }
        out["raw_body"] = json!(body.to_string());
        out
    }
}

fn http_status(v: &Json) -> Option<u64> {
    v.as_u64().filter(|s| (100..=599).contains(s))
}
fn navigation_reason(text: &str) -> Option<&str> {
    const REASONS: &[&str] = &[
        "ERR_HTTP_RESPONSE_CODE_FAILURE",
        "ERR_NAME_NOT_RESOLVED",
        "ERR_CERT_AUTHORITY_INVALID",
        "ERR_CONNECTION_REFUSED",
        "ERR_CONNECTION_RESET",
        "ERR_CONNECTION_TIMED_OUT",
        "ERR_TIMED_OUT",
        "ERR_ABORTED",
    ];
    REASONS
        .iter()
        .copied()
        .find(|c| text.contains(&format!("net::{c}")))
}

/// Crawl4AI's HTTP response and the target document have separate statuses.
/// The service reports a final response on redirects. Older versions may
/// omit it if navigation raised an error. Never derive a status from a URL.
pub(super) fn mark_crawl_failure(out: &mut Json) {
    if out["ok"] != true {
        return;
    }
    let Some(mut data) = out["raw_body"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Json>(s).ok())
    else {
        return;
    };
    let rows = data["results"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let single = rows.len() == 1;
    let row = if single { &rows[0] } else { &data };
    let status =
        http_status(&row["redirected_status_code"]).or_else(|| http_status(&row["status_code"]));
    let failed = data["success"] == false
        || (!rows.is_empty() && rows.iter().all(|x| x["success"] == false));
    let reason = navigation_reason(row["error_message"].as_str().unwrap_or_default());
    if let Some(code) = status {
        out["target_http_status"] = json!(code);
    }
    let http_failed = status.is_some_and(|code| code >= 400);
    let no_content = matches!(status, Some(204 | 205));
    if failed || http_failed || no_content {
        let mut msg = match status {
            Some(code) => format!("Crawl4AI reported target HTTP {code}."),
            None => "Crawl4AI navigation failed without a target HTTP status.".to_owned(),
        };
        if let Some(reason) = reason {
            out["navigation_error"] = json!(reason);
            msg.push_str(&format!(" Browser error: {reason}."));
        }
        out["ok"] = json!(false);
        out["message"] = json!(msg);
        out["empty"] = json!(true);
        out["error_code"] = json!(if http_failed {
            "TARGET_HTTP_ERROR"
        } else if no_content {
            "EMPTY_RESPONSE"
        } else {
            "CRAWL_FAILED"
        });
        // A failed crawl can include a source excerpt, traceback, request
        // headers, scripts and cookies. Return a bounded diagnostic instead.
        let chars = out["raw_body"].as_str().unwrap_or_default().chars().count();
        out["raw_body_chars"] = json!(chars);
        out["truncated"] = json!(true);
        out["raw_body"]=json!(json!({"success":false,"results":[{"success":false,"status_code":status,"navigation_error":reason}]}).to_string());
    } else if let Some(items) = data["results"].as_array_mut() {
        let mut changed = false;
        for item in items {
            if item["success"] == false {
                *item = json!({"success":false,"status_code":http_status(&item["status_code"])});
                out["partial"] = json!(true);
                changed = true;
                continue;
            }
            let markdown = &item["markdown"];
            if markdown
                .as_str()
                .or_else(|| markdown["raw_markdown"].as_str())
                .is_some_and(|s| !s.trim().is_empty())
                && let Some(fields) = item.as_object_mut()
            {
                for key in ["html", "fit_html", "cleaned_html"] {
                    changed |= fields.remove(key).is_some();
                }
            }
        }
        out["truncated"] = json!(changed);
        if changed {
            let chars = out["raw_body"].as_str().unwrap_or_default().chars().count();
            out["raw_body_chars"] = json!(chars);
            out["raw_body"] = json!(data.to_string());
        }
    }
}
