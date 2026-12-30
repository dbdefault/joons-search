use super::budget::{self, Account, Job, Ledger, Store, amount, micros, provider_id, timestamp};
use super::{CREDITS, Checked, GOOGLE, INSTAGRAM, Json, RESULT, START, json};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const IG_ID: &str = "shu8hvrXbJbY3Eb9W";
const GOOGLE_ID: &str = "nFJndFXA5zjCTuudP";
const OWNER: &str = "ZscMwFR5H7eCtWtyh";
const POLICY: &str = "ACTOR_POLICY_CHANGED";
const RUN: &str = "UNVERIFIED_ACTOR_RUN";
const GOOGLE_PAGE: u64 = 4_500;
const GOOGLE_START: u64 = 50;
const USER: &str = "/users/me";
const LIMITS: &str = "/users/me/limits";

pub(super) trait Api {
    fn request(&mut self, path: &str, body: Option<&Json>) -> Checked<Json>;
    fn now(&self) -> Checked<i64>;
}

struct Client {
    token: String,
    deadline: Instant,
}
fn config(path: &str, body: Option<&Json>, token: &str) -> String {
    // All paths are assembled below from constants, checked IDs, integers and a
    // numeric build tag. No user text or token is interpolated into a URL.
    let mut s = format!(
        "url = \"https://api.apify.com/v2{path}\"\nuser-agent = \"JOONS-Search/3.0\"\nheader = \"Authorization: Bearer {token}\"\n"
    );
    if let Some(body) = body {
        s.push_str("header = \"Content-Type: application/json\"\n");
        s.push_str(&format!("data-raw = {}\n", json!(body.to_string())));
    }
    s
}
impl Api for Client {
    fn request(&mut self, path: &str, body: Option<&Json>) -> Checked<Json> {
        let left = self
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs();
        if left == 0 {
            return Err("DEADLINE_EXCEEDED");
        }
        let input = config(path, body, &self.token);
        let value = super::super::academic::https_json(&input, left.min(9), &self.token)?;
        if value.to_string().contains("apify_api_") {
            return Err("UNSAFE_RESPONSE");
        }
        Ok(value)
    }
    fn now(&self) -> Checked<i64> {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "INVALID_CLOCK")?
            .as_millis()
            .try_into()
            .map_err(|_| "INVALID_CLOCK")
    }
}

pub(super) fn dispatch(name: &str, args: &Json, timeout: u64, out: &mut Json) -> Checked<()> {
    let folder = std::env::home_dir()
        .ok_or("NOT_CONFIGURED")?
        .join(".config/joons-search");
    let store = Store::acquire(&folder)?;
    let mut api = Client {
        token: store.key()?,
        deadline: Instant::now() + Duration::from_secs(timeout.min(38)),
    };
    execute(&mut api, &store, name, args, out)
}

fn actor_id(source: &str) -> Checked<&'static str> {
    match source {
        INSTAGRAM => Ok(IG_ID),
        GOOGLE => Ok(GOOGLE_ID),
        _ => Err(POLICY),
    }
}

fn pay_per_event(pricing: &Json) -> bool {
    pricing["pricingModel"] == "PAY_PER_EVENT"
        && pricing
            .get("isPPEPlatformUsagePaidByUser")
            .is_none_or(|v| v == false)
}

fn actor_policy(data: &Json, source: &str, now: i64) -> Checked<String> {
    let (slug, event, unit, min) = match source {
        INSTAGRAM => (
            "instagram-scraper",
            "result",
            budget::INSTAGRAM_UNIT,
            budget::INSTAGRAM_UNIT,
        ),
        GOOGLE => (
            "google-search-scraper",
            "search-page-scraped",
            GOOGLE_PAGE,
            budget::GOOGLE_MIN,
        ),
        _ => return Err(POLICY),
    };
    if data["id"] != actor_id(source)?
        || data["userId"] != OWNER
        || data["username"] != "apify"
        || data["name"] != slug
        || data["isPublic"] != true
        || data["isDeprecated"] != false
        || data["actorPermissionLevel"] != "LIMITED_PERMISSIONS"
    {
        return Err(POLICY);
    }
    let mut current = None;
    let mut latest = 0;
    for p in data["pricingInfos"].as_array().ok_or(POLICY)? {
        let t = timestamp(&p["startedAt"])?;
        if t > now {
            return Err(POLICY);
        } // Re-evaluate announced pricing before resuming.
        if t == latest {
            return Err(POLICY);
        }
        if t > latest {
            current = Some(p);
            latest = t;
        }
    }
    let p = current.ok_or(POLICY)?;
    let events = &p["pricingPerEvent"]["actorChargeEvents"];
    let price = &events[event]["eventTieredPricingUsd"]["FREE"]["tieredEventPriceUsd"];
    if !pay_per_event(p)
        || micros(price, true)? != unit
        || micros(price, false)? != unit
        || micros(&p["minimalMaxTotalChargeUsd"], true)? != min
        || (source == GOOGLE
            && (micros(&events["apify-actor-start"]["eventPriceUsd"], true)? != GOOGLE_START
                || micros(&events["apify-actor-start"]["eventPriceUsd"], false)? != GOOGLE_START))
        || (source == INSTAGRAM && events.as_object().is_none_or(|e| e.len() != 1))
    {
        return Err(POLICY);
    }
    let build = data["taggedBuilds"]["latest"]["buildNumber"]
        .as_str()
        .ok_or(POLICY)?;
    if build.len() > 30
        || build.split('.').count() != 3
        || !build
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    {
        return Err(POLICY);
    }
    Ok(build.to_owned())
}

fn input(source: &str, query: &str, limit: u64) -> Checked<Json> {
    match source {
        GOOGLE => Ok(json!({"queries":query,"maxPagesPerQuery":1,
            "aiOverview":{"scrapeFullAiOverview":false},"aiModeSearch":{"enableAiMode":false},
            "geminiSearch":{"enableGemini":false},"perplexitySearch":{"enablePerplexity":false},
            "chatGptSearch":{"enableChatGpt":false},"copilotSearch":{"enableCopilot":false},
            "maximumLeadsEnrichmentRecords":0,"verifyLeadsEnrichmentEmails":false,
            "websiteContentScraper":{"enable":false},"focusOnPaidAds":false,
            "saveHtml":false,"saveHtmlToKeyValueStore":false})),
        INSTAGRAM => {
            // Keyword discovery itself can consume the entire one-item cap.
            // The validated tag is a single path component on a fixed origin.
            let tag = urlencoding::encode(query.trim_start_matches('#'));
            let url = format!("https://www.instagram.com/explore/tags/{tag}/");
            Ok(json!({"directUrls":[url],"resultsType":"posts",
                "resultsLimit":limit,"addParentData":false}))
        }
        _ => Err(POLICY),
    }
}

fn verify_run(run: &Json, user: &Json, job: &Job) -> Checked<()> {
    let options = &run["options"];
    if run["actId"] != actor_id(&job.source)?
        || run["userId"] != user["id"]
        || !pay_per_event(&run["pricingInfo"])
        || run["platformUsageBillingModel"] == "USER"
        || options["isMaxTotalChargeUsdSetByUser"] != true
        || micros(&options["maxTotalChargeUsd"], true)? != job.hold
        || provider_id(&run["id"])? != job.run.as_deref().ok_or(RUN)?
    {
        return Err(RUN);
    }
    Ok(())
}

pub(super) fn execute(
    api: &mut impl Api,
    store: &Store,
    name: &str,
    args: &Json,
    out: &mut Json,
) -> Checked<()> {
    let user = api.request(USER, None)?.take_data()?;
    budget::check_plan(&user)?;
    let limits = api.request(LIMITS, None)?.take_data()?;
    let now = api.now()?;
    let account = Account::parse(&user, &limits, now)?;
    let mut book = store.load(&account)?;
    store.observe(&account, &mut book)?;
    let available = account.report(&book, now, out)?;
    let id = args["request_id"].as_str().unwrap_or_default();
    if name == CREDITS {
        out["ok"] = json!(true);
        return Ok(());
    }
    out["request_id"] = json!(id);
    if name == RESULT {
        return result(api, store, &account, &user, &mut book, id, out);
    }
    if name != START {
        return Err(POLICY);
    }
    if book.jobs.contains_key(id) {
        return Err("DUPLICATE_REQUEST_ID");
    }
    if let Some(reason) = out["block_reason"].as_str() {
        return Err(match reason {
            "BUDGET_REVIEW_REQUIRED" => "BUDGET_REVIEW_REQUIRED",
            "ACCOUNT_BUSY" => "ACCOUNT_BUSY",
            "BILLING_CYCLE_END" => "BILLING_CYCLE_END",
            _ => "MONTHLY_CAP",
        });
    }
    let source = args["source"].as_str().ok_or(POLICY)?;
    let limit = args["limit"].as_u64().unwrap_or(1);
    let hold = Job::cost(source, limit)?;
    out["run_cap_usd"] = amount(hold);
    if hold > available {
        return Err("INSUFFICIENT_JOONS_BUDGET");
    }
    let actor = actor_id(source)?;
    let metadata = api
        .request(&format!("/actors/{actor}"), None)?
        .take_data()?;
    let build = actor_policy(&metadata, source, api.now()?)?;
    let body = input(source, args["query"].as_str().ok_or(POLICY)?, limit)?;
    let url = format!(
        "/actors/{actor}/runs?maxTotalChargeUsd={}&timeout=90&restartOnError=false&waitForFinish=0&forcePermissionLevel=LIMITED_PERMISSIONS&build={build}",
        amount(hold)
    );
    // Re-read immediately before reserving. Never use a stale balance for a POST.
    let fresh_user = api.request(USER, None)?.take_data()?;
    budget::check_plan(&fresh_user)?;
    let live = api.request(LIMITS, None)?.take_data()?;
    let fresh = api.now()?;
    let a = Account::parse(&fresh_user, &live, fresh)?;
    if fresh_user["id"] != user["id"]
        || live["monthlyUsageCycle"] != limits["monthlyUsageCycle"]
        || fresh < now
        || fresh - now > 30_000
    {
        return Err("PREFLIGHT_CHANGED");
    }
    store.observe(&a, &mut book)?;
    let remaining = a.report(&book, fresh, out)?;
    if out["blocked"] != false || hold > remaining {
        return Err("PREFLIGHT_BLOCKED");
    }
    book.spent = book.spent.max(book.high_water);
    book.jobs.insert(
        id.into(),
        Job {
            source: source.into(),
            limit,
            hold,
            run: None,
            actual: None,
        },
    );
    store.save(&a, &book)?;
    a.report(&book, fresh, out)?;
    // If the network or process dies, this ID remains spent at its maximum.
    out["actor_submitted"] = Json::Null;
    out["submission_state"] = json!("UNKNOWN_DO_NOT_RETRY");
    let run = api.request(&url, Some(&body))?.take_data()?;
    let run_id = provider_id(&run["id"])?;
    let job = book.jobs.get_mut(id).ok_or(RUN)?;
    job.run = Some(run_id.to_owned());
    if let Err(code) = verify_run(&run, &fresh_user, job) {
        book.suspended = true;
        store.save(&a, &book)?;
        return Err(code);
    }
    store.save(&a, &book)?;
    out["actor_submitted"] = json!(true);
    out["submission_state"] = json!("ACCEPTED");
    out["source"] = json!(source);
    out["ok"] = json!(true);
    out["next_tool"] = json!(RESULT);
    Ok(())
}

// A terminal run can report only its startup fee before the page charge
// posts. Keep the full hold until both event counters and the total agree.
fn confirmed_charge(run: &Json, job: &Job, rows: u64) -> Option<u64> {
    let allowed: &[&str] = match job.source.as_str() {
        GOOGLE => &["search-page-scraped", "apify-actor-start"],
        INSTAGRAM => &["result"],
        _ => return None,
    };
    for field in ["chargedEventCounts", "accountedChargedEventCounts"] {
        for (name, count) in run[field].as_object()? {
            if count.as_u64()? != 0 && !allowed.contains(&name.as_str()) {
                return None;
            }
        }
    }
    let counted = |event: &str| {
        let n = run["chargedEventCounts"][event].as_u64()?;
        (n > 0 && run["accountedChargedEventCounts"][event].as_u64() == Some(n)).then_some(n)
    };
    let expected = match job.source.as_str() {
        GOOGLE if counted("search-page-scraped")? == 1 => counted("apify-actor-start")?
            .checked_mul(GOOGLE_START)?
            .checked_add(GOOGLE_PAGE)?,
        INSTAGRAM => {
            let n = counted("result")?;
            if n < rows || n > job.limit {
                return None;
            }
            n.checked_mul(budget::INSTAGRAM_UNIT)?
        }
        _ => return None,
    };
    let charge = micros(&run["usageTotalUsd"], true).ok()?;
    (charge == expected).then_some(charge)
}

fn instagram_kind(row: &Json) -> Option<&'static str> {
    let address = row["url"].as_str()?;
    if !address.starts_with("https://") || address.contains('\\') {
        return None;
    }
    let u = url::Url::parse(address).ok()?;
    if !matches!(u.domain(), Some("www.instagram.com" | "instagram.com"))
        || u.port().is_some()
        || u.password().is_some()
        || !u.username().is_empty()
    {
        return None;
    }
    let parts: Vec<_> = u.path().trim_end_matches('/').split('/').collect();
    match parts.as_slice() {
        ["", "p" | "reel" | "tv", id]
            if !id.is_empty()
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c)) =>
        {
            Some("post")
        }
        ["", "explore", "tags", tag] if !tag.is_empty() => Some("hashtag"),
        _ => None,
    }
}

fn result(
    api: &mut impl Api,
    store: &Store,
    a: &Account,
    user: &Json,
    book: &mut Ledger,
    id: &str,
    out: &mut Json,
) -> Checked<()> {
    let job = book.jobs.get(id).ok_or("UNKNOWN_REQUEST_ID")?.clone();
    let rid = job
        .run
        .as_deref()
        .ok_or("SUBMISSION_UNCONFIRMED_DO_NOT_RETRY")?;
    let run = api
        .request(&format!("/actor-runs/{rid}"), None)?
        .take_data()?;
    if let Err(code) = verify_run(&run, user, &job) {
        book.suspended = true;
        store.save(a, book)?;
        return Err(code);
    }
    let status = run["status"].as_str().ok_or(RUN)?;
    out["source"] = json!(job.source);
    out["run_cap_usd"] = amount(job.hold);
    match status {
        "READY" | "RUNNING" | "ABORTING" | "TIMING-OUT" => {
            out["status"] = json!(status);
            out["pending"] = json!(true);
            out["ok"] = json!(true);
            return Ok(());
        }
        "SUCCEEDED" | "FAILED" | "TIMED-OUT" | "ABORTED" => {}
        _ => return Err(RUN),
    }
    out["status"] = json!(status);
    out["pending"] = json!(false);
    if run["usageTotalUsd"].is_number() {
        let reported = micros(&run["usageTotalUsd"], true)?;
        if reported > job.hold || job.actual.is_some_and(|prior| prior != reported) {
            book.suspended = true;
            store.save(a, book)?;
            return Err("CHARGE_MISMATCH");
        }
    }
    out["settlement_pending"] = json!(job.actual.is_none());
    out["reservation_retained"] = json!(job.actual.is_none());
    if status == "FAILED" {
        return Err("ACTOR_FAILED");
    }
    let dataset = provider_id(&run["defaultDatasetId"])?;
    let fields = if job.source == GOOGLE {
        "searchQuery,organicResults,relatedQueries,error"
    } else {
        "url,shortCode,caption,timestamp,likesCount,commentsCount,ownerUsername,name,searchTerm,postsCount,error"
    };
    let items = api.request(
        &format!(
            "/datasets/{dataset}/items?format=json&limit={}&fields={fields}",
            job.limit
        ),
        None,
    )?;
    let rows = items
        .as_array()
        .filter(|rows| rows.len() <= job.limit as usize)
        .ok_or("INVALID_DATASET")?;
    let errors = rows
        .iter()
        .filter(|row| !row.is_object() || !row["error"].is_null())
        .count();
    let count = (rows.len() - errors) as u64;
    let charge = confirmed_charge(&run, &job, count);
    out["charge_verified"] = json!(charge.is_some());
    if let Some(actual) = job.actual.or(charge) {
        if job.actual.is_none() {
            book.spent = book.spent.saturating_add(actual).max(a.used);
            book.jobs.get_mut(id).ok_or(RUN)?.actual = Some(actual);
            store.save(a, book)?;
            a.report(book, api.now()?, out)?;
        }
        out["run_charge_usd"] = amount(actual);
        out["settlement_pending"] = json!(false);
        out["reservation_retained"] = json!(false);
    }
    let mut partial = status != "SUCCEEDED" || errors > 0;
    if job.source == INSTAGRAM {
        let (mut posts, mut tags) = (0u64, 0u64);
        for row in rows.iter().filter(|row| row["error"].is_null()) {
            match instagram_kind(row) {
                Some("post") => posts += 1,
                Some("hashtag") => tags += 1,
                _ => {}
            }
        }
        partial |= posts < count;
        out["post_count"] = json!(posts);
        out["hashtag_count"] = json!(tags);
        out["result_kind"] = json!(match (posts, tags, count) {
            (_, _, 0) => "empty",
            (n, _, total) if n == total => "posts",
            (_, n, total) if n == total => "hashtag_metadata",
            (0, 0, _) => "unclassified",
            _ => "mixed",
        });
    }
    out["partial"] = json!(partial);
    out["result_count"] = json!(count);
    out["raw_body"] = items;
    out["ok"] = json!(true);
    if errors > 0 && out["result_count"] == 0 {
        return Err("ACTOR_RESULT_ERROR");
    }
    if status != "SUCCEEDED" && out["result_count"] == 0 {
        return Err("ACTOR_INCOMPLETE");
    }
    Ok(())
}

trait Envelope {
    fn take_data(self) -> Checked<Json>;
}
impl Envelope for Json {
    fn take_data(mut self) -> Checked<Json> {
        if self["data"].is_object() {
            Ok(self["data"].take())
        } else {
            Err("INVALID_APIFY_RESPONSE")
        }
    }
}
