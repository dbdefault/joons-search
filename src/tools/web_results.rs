//! Public rows for routed web search and named SearXNG tools.
use super::{Json, annotate_searxng, json, link_matches};
use std::collections::BTreeMap;
use url::Url;

fn within(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|p| p.ends_with('.'))
}

pub(super) fn direct(raw: &str) -> Option<Url> {
    // Url::parse alone silently converts http:///url?... to a host named "url".
    if raw.len() > 8192
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || rest.starts_with('/')
        || rest.split(['/', '?', '#']).next()?.contains('@')
    {
        return None;
    }
    let u = Url::parse(raw).ok()?;
    let domain = u.domain()?;
    let h = domain.strip_suffix('.').unwrap_or(domain);
    if !h.contains('.')
        || h.len() > 253
        || h.split('.').any(|p| {
            p.is_empty()
                || p.len() > 63
                || p.starts_with('-')
                || p.ends_with('-')
                || !p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || !u.username().is_empty()
        || u.password().is_some()
        || ["local", "internal", "localhost", "home.arpa"]
            .iter()
            .any(|suffix| within(h, suffix))
    {
        return None;
    }
    Some(u)
}

fn google_redirect(url: &Url) -> bool {
    let host = url.domain().unwrap_or("").trim_end_matches('.');
    [
        "google.com",
        "google.co.kr",
        "google.com.hk",
        "google.de",
        "google.co.jp",
        "google.co.uk",
    ]
    .iter()
    .any(|s| within(host, s))
        && matches!(url.path(), "/url" | "/url/")
}

// Only decode an explicit HTTP(S) target. Never fetch a supplied URL here.
fn destination(row: &Json, recovered: Option<&str>) -> Option<(Url, bool)> {
    let raw = row["url"].as_str()?;
    let placeholder = raw.starts_with("http:///url?")
        || raw.starts_with("https:///url?")
        || raw.starts_with("/url?");
    let query = if placeholder {
        if row["engine"] != "google" || raw.len() > 8192 {
            return None;
        }
        raw.split_once('?')?.1.split('#').next()?
    } else {
        let u = direct(raw)?;
        if !google_redirect(&u) {
            return Some((u, false));
        }
        raw.split_once('?')?.1.split('#').next()?
    };
    let mut target = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if !matches!(key.as_ref(), "q" | "url") {
            continue;
        }
        if value.is_empty() {
            continue;
        }
        // Some Google wrappers carry ordinary search text in q alongside url.
        // Never reinterpret malformed URL-like values as a safe destination.
        if key == "q" && !value.contains(':') && !value.starts_with('/') {
            continue;
        }
        if target.is_some() {
            return None;
        }
        let u = direct(&value)?;
        if google_redirect(&u) {
            return None;
        }
        target = Some(u);
    }
    let u = target.or_else(|| direct(recovered?))?;
    (!google_redirect(&u)).then_some((u, true))
}

fn explicit_host(host: &str) -> bool {
    host.trim_end_matches('.').split('.').any(|label| {
        matches!(
            label,
            "xxx"
                | "porn"
                | "pornhub"
                | "xvideos"
                | "xnxx"
                | "xhamster"
                | "redtube"
                | "youporn"
                | "tube8"
                | "onlyfans"
                | "hentai"
                | "spankbang"
                | "chaturbate"
                | "brazzers"
                | "sex"
                | "javhd"
                | "jable"
                | "pornsite"
                | "adultvideos"
                | "sexvideos"
        ) || label.starts_with("pornhub")
            || label.ends_with("porn")
            || label.starts_with("xvideos")
    })
}

fn sites(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|t| t.trim_matches(['(', ')', '"']).to_lowercase())
        .filter_map(|t| {
            let s = t
                .strip_prefix("site:")?
                .trim_start_matches("*.")
                .trim_start_matches('.');
            // A malformed explicit domain cannot silently remove the restriction.
            let s = s
                .strip_prefix("https://")
                .or_else(|| s.strip_prefix("http://"))
                .unwrap_or(s);
            Some(
                direct(&format!("https://{s}"))
                    .and_then(|u| u.domain().map(|d| d.trim_end_matches('.').to_owned()))
                    .unwrap_or_default(),
            )
        })
        .collect()
}

fn relevant(terms: &[String], row: &Json) -> bool {
    if terms.is_empty() {
        return true;
    }
    let text = format!(
        "{} {}",
        row["title"].as_str().unwrap_or(""),
        row["content"].as_str().unwrap_or("")
    )
    .to_lowercase();
    text.contains(&terms[0])
        || terms
            .iter()
            .filter(|t| text.contains(t.as_str()))
            .take(2)
            .count()
            == 2
}

/// Rank the supplied page without changing the cached data or follow-up
/// link recovery. No retries, paid actors or additional engines are called.
pub(super) fn route_score(args: &Json, page: &Json, china: bool) -> Option<(u64, u64, u64)> {
    if page["ok"] != true || !page["raw_body"].is_string() {
        return None;
    }
    let q = args["query"].as_str().unwrap_or_default();
    if sites(q).is_empty() && !(china && q.chars().any(|c| matches!(c, '一'..='鿿'))) {
        return None;
    }
    let mut preview = page.clone();
    preview["target_region"] = json!(if china { "china" } else { "global" });
    preview["requested_route"] = json!(args["route"].as_str().unwrap_or("auto"));
    if china {
        preview["fallback_used"] = json!(true);
    }
    let view = present(args, preview);
    Some((
        view["lexical_match"]["year_match_count"]
            .as_u64()
            .unwrap_or(0),
        view["lexical_match"]["matching_count"]
            .as_u64()
            .unwrap_or(0),
        view["valid_result_count"].as_u64()?,
    ))
}

pub(super) fn present(args: &Json, mut page: Json) -> Json {
    let Ok(mut raw) = serde_json::from_str::<Json>(page["raw_body"].as_str().unwrap_or("")) else {
        return page;
    };
    let Some(rows) = raw.get_mut("results").and_then(Json::as_array_mut) else {
        return page;
    };
    let original = rows.len();
    let upstream_ok = page["ok"] == true;
    let pending = page["link_recovery"]["pending"] == true;
    let prior_candidates = page["link_recovery"]["candidates"].as_u64().unwrap_or(0);
    let prior_recheck = page["link_recovery"]["rechecked"] == true;
    let query = args["query"].as_str().unwrap_or_default();
    let domains = sites(query);
    let china = page["target_region"] == "china"
        || args["target_region"] == "china"
        || page["upstream"] == "searxng_cn";
    let fallback = china
        && matches!(
            page["actual_host"].as_str(),
            Some("seattle" | "frankfurt" | "tokyo")
        );
    // A multi-region query can select its original Shanghai page again.
    // Do not let it evade the same relevance rule used for alternate pages.
    let mut terms = Vec::new();
    if china
        && (fallback
            || page["fallback_used"] == true
            || page["requested_route"] == "auto" && args["fallback"] != "deny")
    {
        for word in query
            .split_whitespace()
            .filter(|w| !w.contains(':'))
            .take(32)
        {
            for t in word
                .split(|c: char| !c.is_alphanumeric())
                .filter(|t| t.chars().any(|c| matches!(c, '一'..='鿿')) && t.chars().count() >= 2)
            {
                let t = t.to_lowercase();
                if terms.len() < 24 && !terms.contains(&t) {
                    terms.push(t);
                }
            }
        }
    }
    let resolved: BTreeMap<_, _> = page["link_recovery"]["links"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| Some((l["index"].as_u64()? as usize, l["url"].as_str()?)))
        .collect();
    let mut positions = Vec::new();
    let mut homepages = 0;
    let (mut invalid, mut off_site, mut off_topic, mut adult) = (0usize, 0usize, 0usize, 0usize);
    let mut repaired = Vec::new();
    for (i, mut row) in std::mem::take(rows).into_iter().enumerate() {
        let Some((url, changed)) = destination(&row, resolved.get(&i).copied()) else {
            invalid += 1;
            continue;
        };
        let host = url.domain().unwrap_or_default().trim_end_matches('.');
        if china && url.path() == "/" && url.query().is_none() && url.fragment().is_none() {
            homepages += 1;
            continue;
        }
        if explicit_host(host) || row["is_adult"] == true || row["nsfw"] == true {
            adult += 1;
            continue;
        }
        if !domains.is_empty() && !domains.iter().any(|s| !s.is_empty() && within(host, s)) {
            off_site += 1;
            continue;
        }
        if !relevant(&terms, &row) {
            off_topic += 1;
            continue;
        }
        if changed {
            row["url"] = json!(url.as_str());
            if let Some(map) = row.as_object_mut() {
                map.remove("parsed_url");
            }
            repaired.push(json!({"index":rows.len(),"url":url.as_str()}));
        }
        positions.push(i);
        rows.push(row);
    }
    let count = rows.len();
    let dropped = original - count;
    let restricted = !terms.is_empty() || adult > 0 ||
        !domains.is_empty() && (dropped > 0 || page["attempts"].as_array().is_some_and(|a|
        a.iter().any(|a| matches!((a["result_count"].as_u64(),a["valid_result_count"].as_u64()),(Some(x),Some(y)) if x>y))));
    if dropped > 0 || !repaired.is_empty() || restricted {
        // Rebuild indexes against the visible rows, never against hidden titles.
        if restricted {
            for k in ["answers", "infoboxes", "suggestions", "corrections"] {
                if let Some(v) = raw.get_mut(k) {
                    *v = json!([]);
                }
            }
            if let Some(attempts) = page["attempts"].as_array_mut() {
                for att in attempts {
                    if let Some(map) = att.as_object_mut() {
                        map.remove("answers");
                    }
                }
            }
        }
        if let Some(map) = page.as_object_mut() {
            for k in [
                "result_sources",
                "engine_status",
                "source_checks",
                "lexical_match",
                "answers",
                "destination_urls",
                "recommended_results",
                "site_matches",
                "link_recovery",
            ] {
                map.remove(k);
            }
        }
        page["raw_body"] = json!(raw.to_string());
        let was_partial = page["partial"] == true;
        page = annotate_searxng(page);
        if let Some(hint) = link_matches(query, &page) {
            page["lexical_match"] = hint;
        }
        if !repaired.is_empty() || pending || prior_candidates != 0 {
            page["link_recovery"] = json!({
                "links":repaired,"recovered":repaired.len(),"pending":pending,
                "candidates":prior_candidates.max(repaired.len() as u64),
                "rechecked":prior_recheck,"resolver":"local-google-redirect",
            });
        }
        page["partial"] = json!(was_partial || page["partial"] == true || dropped > 0);
        if count == 0 && original > 0 && upstream_ok {
            page["ok"] = json!(false);
            page["error_code"] = json!("NO_USABLE_RESULTS");
        }
    }
    if page["ok"] == true {
        page["results"] = raw["results"].clone();
    }
    page["upstream_result_count"] = json!(original);
    page["valid_result_count"] = json!(count);
    page["result_count"] = json!(count);
    page["result_quality"] = json!({"original_indices":positions,"invalid_url":invalid,"off_site":off_site,"off_topic":off_topic,
        "homepage":homepages,"adult":adult,"recovered":repaired.len(),"filtered":dropped,"china_fallback":fallback,"keyword_filter":!terms.is_empty()});
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reply(rows: Json) -> Json {
        json!({"ok":true,"raw_body":json!({"results":rows}).to_string()})
    }
    #[test]
    fn reject_ambiguous_targets_and_missing_hosts() {
        for address in [
            "https:///gov.cn/",
            "http://127.0.0.1/",
            "https://bad..example/",
            "https://gov.cn@www.gov.cn/",
            "https://user:secret@gov.cn/",
            "https://example.local/",
            "https://[::1]/",
            "https://example.org/a b",
            "http:///url?url=https://gov.cn/&q=https://bad.example/",
            "http:///url?url=javascript:boom&url=https://gov.cn/",
            "https://www.google.com/url?q=https%3A%2F%2Fwww.google.com%2Furl%3Furl%3Dhttps%3A%2F%2Fexample.com",
        ] {
            assert!(destination(&json!({"url":address,"engine":"google"}), None).is_none());
        }
        assert!(
            destination(
                &json!({"url":"/url?q=https://gov.cn/","engine":"other"}),
                None
            )
            .is_none()
        );
    }
    #[test]
    fn parsed_results_remain_when_raw_body_is_omitted_or_rebuilt() {
        let v = reply(json!([
            {"url":"https://example.org/ok","title":"visible"},
            {"url":"javascript:alert(1)","title":"hidden"}
        ]));
        let page = present(&json!({"query":"visible"}), v);
        assert_eq!(page["results"][0]["title"], "visible");
        assert_eq!(
            page["results"],
            json::parse(page["raw_body"].as_str().unwrap()).unwrap()["results"]
        );
        assert_eq!(page["result_count"], 1);
        assert!(!page["raw_body"].as_str().unwrap().contains("javascript"));

        let out =
            super::super::finalize_search_result("search.web", &json!({"query":"visible"}), page);
        assert!(out.get("raw_body").is_none());
        assert_eq!(out["include_raw"], false);
        assert_eq!(out["results"][0]["title"], "visible");
        assert!(!out.to_string().contains("javascript"));
    }

    #[test]
    fn include_raw_is_opt_in_and_failures_keep_their_body() {
        let args = json!({"query":"visible"});
        let page = present(
            &args,
            reply(json!([{"url":"https://example.org/ok","title":"visible"}])),
        );
        let default = super::super::finalize_search_result("search.web", &args, page.clone());
        assert!(default.get("raw_body").is_none());
        assert_eq!(default["include_raw"], false);
        let raw = super::super::finalize_search_result(
            "search.web",
            &json!({"query":"visible","include_raw":true}),
            page.clone(),
        );
        assert!(raw["raw_body"].is_string());
        assert_eq!(raw["include_raw"], true);
        let mut fallback_page = page;
        fallback_page["fallback_used"] = json!(true);
        let fallback = super::super::finalize_search_result("search.web", &args, fallback_page);
        assert!(fallback["raw_body"].is_string());

        let mut failed = reply(json!([{"url":"https://example.org/ok","title":"visible"}]));
        failed["ok"] = json!(false);
        failed["error_code"] = json!("SEARXNG_ENGINES_UNRESPONSIVE");
        let out = super::super::finalize_search_result("search.web", &args, failed);
        assert!(out["raw_body"].is_string());
        assert!(out.get("include_raw").is_none());
    }

    #[test]
    fn cache_hints_are_reindexed_or_hidden() {
        let mut v = reply(json!([
            {"url":"https://bad.example","title":"offsite"},
            {"url":"http:///url?sa=x","engine":"google","title":"one"},
            {"url":"http:///url?sa=t","engine":"google","title":"two"}
        ]));
        v["link_recovery"] = json!({"links":[{"index":1,"url":"https://www.gov.cn/in"}],"candidates":2,"pending":true});
        let v = present(&json!({"query":"site:gov.cn"}), v);
        assert_eq!(v["result_count"], 1);
        assert_eq!(v["link_recovery"]["links"][0]["index"], 0);
        assert_eq!(v["link_recovery"]["pending"], true);
        assert_eq!(v["result_quality"]["original_indices"], json!([1]));
        assert!(!v.to_string().contains("offsite"));
    }
    #[test]
    fn preserve_upstream_failures_and_query_semantics() {
        let mut v = reply(json!([null, {}]));
        v["ok"] = json!(false);
        v["error_code"] = json!("SEARXNG_INVALID_RESPONSE");
        assert_eq!(
            present(&json!({}), v)["error_code"],
            "SEARXNG_INVALID_RESPONSE"
        );
        let idn = reply(json!([{"url":"https://www.한국.kr/path"}]));
        assert_eq!(
            present(&json!({"query":"SITE:한국.kr"}), idn)["result_count"],
            1
        );
        let mut v = reply(json!([{"url":"https://www.gov.cn/news","title":"English version"}]));
        v["target_region"] = json!("china");
        v["actual_host"] = json!("shanghai");
        assert_eq!(
            present(&json!({"query":"新巨丰 收到利乐赔偿款"}), v)["result_count"],
            1
        );
    }
}
