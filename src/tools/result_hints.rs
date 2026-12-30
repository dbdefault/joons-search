//! Local hints about one SearXNG response. No network requests, retries or
//! changes to the provider's rows. A text match cannot verify a source.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value as Json, json};

fn github_pair(name: &str) -> Option<(&str, &str)> {
    let (owner, repo) = name.split_once('/')?;
    let valid = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    if owner.is_empty()
        || repo.is_empty()
        || owner.len() > 39
        || repo.len() > 100
        || !owner.bytes().all(valid)
        || matches!(repo, "." | "..")
        || !repo.bytes().all(|b| valid(b) || matches!(b, b'_' | b'.'))
    {
        return None;
    }
    Some((owner, repo))
}

/// Only a repository explicitly identified in a GitHub title and a direct
/// GitHub repository URL can be compared. Skip mentions, redirects, mirrors
/// and ambiguous or malformed paths rather than treating them as conflicts.
pub(super) fn github_agrees(row: &Json) -> Option<bool> {
    github_agrees_at(row, row["url"].as_str()?)
}

fn github_agrees_at(row: &Json, raw: &str) -> Option<bool> {
    let title = row["title"].as_str()?.trim();
    let text = title
        .strip_prefix("GitHub - ")
        .or_else(|| title.strip_suffix(" - GitHub"))?
        .trim();
    let candidate = text.split_once(": ").map_or(text, |(slug, _)| slug);
    let (owner, repo) = github_pair(candidate)?;
    if raw.len() > 8192 || raw.chars().any(|c| c.is_control() || c == '\\') {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !matches!(url.host_str(), Some("github.com" | "www.github.com"))
    {
        return None;
    }
    let mut path = url.path_segments()?;
    let (account, project) = (path.next()?, path.next()?);
    if matches!(
        account.to_ascii_lowercase().as_str(),
        "settings"
            | "orgs"
            | "users"
            | "topics"
            | "collections"
            | "marketplace"
            | "sponsors"
            | "features"
            | "apps"
            | "login"
            | "search"
            | "about"
            | "events"
            | "enterprises"
            | "organizations"
            | "explore"
            | "security"
            | "resources"
    ) {
        return None;
    }
    let actual = format!("{account}/{project}");
    let (account, project) = github_pair(&actual)?;
    Some(
        owner.eq_ignore_ascii_case(account)
            && (repo.eq_ignore_ascii_case(project)
                || project
                    .strip_suffix(".git")
                    .is_some_and(|p| repo.eq_ignore_ascii_case(p))),
    )
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Use only balanced, short, explicit quotation pairs for preference.
/// The original input is sent unchanged to each selected engine.
pub(super) fn phrases(query: &str) -> Vec<String> {
    let mut parts = query.split('"');
    let mut result = Vec::new();
    parts.next();
    while let (Some(text), Some(_)) = (parts.next(), parts.next()) {
        if text.len() <= 256 && !text.trim().is_empty() {
            result.push(normalize(text));
            if result.len() == 4 {
                break;
            }
        }
    }
    result
}

pub(super) fn phrase_hits(phrases: &[String], title: &str) -> usize {
    if phrases.is_empty() {
        return 0;
    }
    let value = normalize(title);
    phrases
        .iter()
        .filter(|p| {
            value.match_indices(p.as_str()).any(|(i, _)| {
                // Do not count "video games" as the phrase "video game".
                // Unsegmented scripts can appear next to other characters.
                let joined = |a: Option<char>, b: Option<char>| {
                    a.zip(b).is_some_and(|(x, y)| {
                        x.is_ascii_alphanumeric() && y.is_ascii_alphanumeric()
                    })
                };
                !joined(value[..i].chars().next_back(), p.chars().next())
                    && !joined(p.chars().next_back(), value[i + p.len()..].chars().next())
            })
        })
        .count()
}

#[derive(Default)]
struct Engine {
    count: usize,
    suspended: bool,
    errors: BTreeSet<&'static str>,
}

fn engine_name(value: &Json) -> Option<&str> {
    let name = value.as_str()?.trim();
    (!name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_.".contains(c)))
    .then_some(name)
}

fn failure(cause: &str) -> &'static str {
    let code = |n: &str| cause.split(|c: char| !c.is_ascii_digit()).any(|t| t == n);
    if cause.contains("too many requests") || cause.contains("rate limit") || code("429") {
        "RATE_LIMITED"
    } else if cause.contains("access denied") || cause.contains("captcha") || code("403") {
        "ACCESS_RESTRICTED"
    } else if cause.contains("timeout") || cause.contains("timed out") {
        "TIMEOUT"
    } else {
        "ENGINE_UNAVAILABLE"
    }
}

/// Re-evaluate against the same raw rows after foreground or background
/// recovery. Only an opaque Google URL can be replaced for this comparison.
pub(super) fn attach_sources(payload: &mut Json, results: &[Json]) {
    let mut recovered = BTreeMap::new();
    for link in payload["link_recovery"]["links"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let (Some(i), Some(url)) = (link["index"].as_u64(), link["url"].as_str()) {
            recovered.entry(i as usize).or_insert(url);
        }
    }
    let mut compared = 0;
    let mut conflicts = Vec::new();
    for (i, row) in results.iter().enumerate() {
        let Some(url) = row["url"].as_str() else {
            continue;
        };
        let address = if row["engine"] == "google" && url.starts_with("http:///url?") {
            recovered.get(&i).copied().unwrap_or(url)
        } else {
            url
        };
        if let Some(agrees) = github_agrees_at(row, address) {
            compared += 1;
            if !agrees {
                conflicts.push(i);
            }
        }
    }
    if compared > 0 {
        if !conflicts.is_empty()
            && let Some(top) = payload
                .pointer_mut("/lexical_match/top_matches")
                .and_then(Json::as_array_mut)
        {
            top.retain(|m| {
                m["index"]
                    .as_u64()
                    .is_none_or(|i| conflicts.binary_search(&(i as usize)).is_err())
            });
        }
        payload["source_checks"] =
            json!({"github_compared":compared,"github_title_conflicts":conflicts});
    }
}

pub(super) fn attach(payload: &mut Json, results: &[Json], failures: &Json) {
    attach_sources(payload, results);
    let mut engines = BTreeMap::<&str, Engine>::new();
    let mut truncated = false;
    const LIMIT: usize = 64;
    for row in results {
        let mut seen = BTreeSet::new();
        for engine in std::iter::once(&row["engine"])
            .chain(row["engines"].as_array().into_iter().flatten())
            .filter_map(engine_name)
        {
            if engines.len() == LIMIT && !engines.contains_key(engine) {
                truncated = true;
                continue;
            }
            if seen.insert(engine) {
                engines.entry(engine).or_default().count += 1;
            }
        }
    }
    for pair in failures.as_array().into_iter().flatten() {
        let (Some(name), Some(reason)) = (engine_name(&pair[0]), pair[1].as_str()) else {
            continue;
        };
        if engines.len() == LIMIT && !engines.contains_key(name) {
            truncated = true;
            continue;
        }
        let e = engines.entry(name).or_default();
        let lower = reason.trim().to_ascii_lowercase();
        e.suspended |= lower.starts_with("suspended");
        e.errors.insert(failure(&lower));
    }
    if !engines.is_empty() {
        let rows = engines
            .into_iter()
            .map(|(name, e)| {
                json!({
                    "engine":name,"result_count":e.count,"suspended":e.suspended,"errors":e.errors
                })
            })
            .collect::<Vec<_>>();
        payload["engine_status"] = json!({"engines":rows,"truncated":truncated});
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_titles_and_non_repository_destinations_do_not_count() {
        let link = "https://github.com/example/right";
        for title in [
            "GitHub - different/name and more info",
            "Hints for other/thing",
            "GitHub - ./right",
            "GitHub - a/b/c",
            "no slash - GitHub",
            "GitHub - a/b:component",
        ] {
            assert_eq!(
                github_agrees(&json!({"title":title,"url":link})),
                None,
                "{title}"
            );
        }
        for url in [
            "//github.com/x/y",
            "https://a.example/github.com/x/y",
            "https://github.com/a%2Fb/repo",
            "https://github.com/account",
            "https://other@github.com/x/y",
            "https://github.com:5000/x/y",
            "https://github.com/../issues",
            "https://github.com/topics/rust",
            "https://github.com/orgs/name",
            "https://github.com/users/account",
            "https://github.com/settings/profile",
        ] {
            assert_eq!(
                github_agrees(&json!({"title":"GitHub - example/right","url":url})),
                None,
                "{url}"
            );
        }
        for title in [
            "example/right - GitHub",
            "example/right: useful library - GitHub",
            "GitHub - Example/Right",
            "GitHub - example/right: details",
        ] {
            assert_eq!(
                github_agrees(&json!({"title":title,"url":link})),
                Some(true)
            );
            assert_eq!(
                github_agrees(&json!({"title":title,"url":"https://github.com/x/y"})),
                Some(false)
            );
        }
    }

    #[test]
    fn summaries_bound_labels_and_preserve_distinct_errors() {
        let rows = (0..75)
            .map(|n| json!({"engine":format!("engine {n}")}))
            .collect::<Vec<_>>();
        let mut out = json!({});
        attach(
            &mut out,
            &rows,
            &json!([
                ["engine 0", "4032 rows"],
                ["engine 0", "HTTP 403"],
                ["engine 0", "Timed out"],
                ["engine 0", "Suspended: 429"],
                ["ignored", "timeout"],
                ["https://example.invalid/private", "data"]
            ]),
        );
        let status = &out["engine_status"];
        assert_eq!(status["truncated"], true);
        assert_eq!(status["engines"].as_array().unwrap().len(), 64);
        let row = &status["engines"][0];
        assert_eq!(
            row["errors"],
            json!([
                "ACCESS_RESTRICTED",
                "ENGINE_UNAVAILABLE",
                "RATE_LIMITED",
                "TIMEOUT"
            ])
        );
        assert_eq!(row["suspended"], true);
        assert!(!status.to_string().contains("private"));
    }

    #[test]
    fn quoted_phrase_preference_does_not_match_a_fragment_of_an_english_word() {
        let terms = phrases(r#""video game" "한글 예시" "unterminated"#);
        assert_eq!(terms, ["video game", "한글 예시"]);
        assert_eq!(phrase_hits(&terms, "video games"), 0);
        assert_eq!(phrase_hits(&terms, "video  game / 한글 예시"), 2);
        assert_eq!(phrase_hits(&terms, "(video game)"), 1);
    }
}
