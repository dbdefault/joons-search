use super::budget::{Account, Store, micros, timestamp};
use super::provider::{Api, execute};
use super::*;
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const USER: &str = "AAAAAAAAAAAAAAAAA";
const RUN: &str = "BBBBBBBBBBBBBBBBB";
const DATA: &str = "CCCCCCCCCCCCCCCCC";
const ACT: &str = "shu8hvrXbJbY3Eb9W";
const G: &str = "nFJndFXA5zjCTuudP";
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "apify-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&p).unwrap();
        Self(p)
    }
    fn store(&self) -> Store {
        Store::acquire(&self.0).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Mock {
    user: Json,
    limits: Json,
    metadata: Json,
    run: Json,
    rows: Json,
    now: i64,
    posts: Vec<(String, Json)>,
    calls: usize,
    fail: usize,
    change: Option<Json>,
}
impl Mock {
    fn new(usage: Json) -> Self {
        let pricing = json!({"pricingModel":"PAY_PER_EVENT","minimalMaxTotalChargeUsd":0.0027,
        "startedAt":"2026-02-20T12:24:59.754Z","pricingPerEvent":{"actorChargeEvents":{
            "result":{"eventTieredPricingUsd":{"FREE":{"tieredEventPriceUsd":0.0027}}}
        }}});
        Self {
            user: json!({"id":USER,"isPaying":false,"plan":{"id":"Free","tier":"FREE","isEnabled":true,
                "monthlyBasePriceUsd":0,"monthlyUsageCreditsUsd":5}}),
            limits: json!({"monthlyUsageCycle":{"startAt":"2026-12-03T00:00:00.000Z","endAt":"2027-01-02T23:59:59.999Z"},
                "limits":{"maxMonthlyUsageUsd":5},"current":{"monthlyUsageUsd":usage,"activeActorJobCount":0}}),
            metadata: json!({"id":ACT,"userId":"ZscMwFR5H7eCtWtyh","username":"apify","name":"instagram-scraper",
                "isPublic":true,"isDeprecated":false,"actorPermissionLevel":"LIMITED_PERMISSIONS",
                "taggedBuilds":{"latest":{"buildNumber":"0.0.914"}},"pricingInfos":[pricing]}),
            run: json!({"id":RUN,"actId":ACT,"userId":USER,"status":"SUCCEEDED","defaultDatasetId":DATA,
                "options":{"maxTotalChargeUsd":0.0027,"isMaxTotalChargeUsdSetByUser":true},
                "pricingInfo":pricing,"usageTotalUsd":0.0027,
                "chargedEventCounts":{"result":1},"accountedChargedEventCounts":{"result":1}}),
            rows: json!([{"caption":"public"}]),
            now: timestamp(&json!("2026-12-28T00:00:00Z")).unwrap(),
            posts: vec![],
            calls: 0,
            fail: 0,
            change: None,
        }
    }
    fn call(&mut self, store: &Store, name: &str, args: Json) -> Checked<Json> {
        validate(name, &args)?;
        let mut out = json!({"ok":false,"actor_submitted":false});
        execute(self, store, name, &args, &mut out)?;
        Ok(out)
    }
    fn start(&mut self, s: &Store) -> Checked<Json> {
        self.call(s, START, job())
    }
    fn credits(&mut self, s: &Store) -> Checked<Json> {
        self.call(s, CREDITS, json!({}))
    }
    fn result(&mut self, s: &Store) -> Checked<Json> {
        self.call(s, RESULT, json!({"request_id":"contract-001"}))
    }
}
impl Api for Mock {
    fn now(&self) -> Checked<i64> {
        Ok(self.now)
    }
    fn request(&mut self, path: &str, body: Option<&Json>) -> Checked<Json> {
        self.calls += 1;
        if let Some(input) = body {
            assert!(path.starts_with(&format!(
                "/actors/{}/runs?",
                self.metadata["id"].as_str().unwrap()
            )));
            assert!(
                path.contains("restartOnError=false")
                    && path.contains("forcePermissionLevel=LIMITED_PERMISSIONS")
            );
            self.posts.push((path.to_string(), input.clone()));
        }
        if self.fail == self.calls {
            return Err("NETWORK");
        }
        if self.calls == 5
            && let Some(new) = self.change.take()
        {
            self.limits = new;
        }
        let data = match path {
            "/users/me" => &self.user,
            "/users/me/limits" => &self.limits,
            p if p == format!("/actors/{}", self.metadata["id"].as_str().unwrap()) => {
                &self.metadata
            }
            p if body.is_some() || p == format!("/actor-runs/{RUN}") => &self.run,
            p if p.starts_with(&format!("/datasets/{DATA}/items?format=json&limit=")) => {
                let limit = self.posts.last().unwrap().1["resultsLimit"]
                    .as_u64()
                    .unwrap_or(1);
                assert!(p.contains(&format!("&limit={limit}&fields=")));
                return Ok(self.rows.clone());
            }
            _ => panic!("unexpected endpoint"),
        };
        Ok(json!({"data":data}))
    }
}
fn job() -> Json {
    json!({"source":INSTAGRAM,"request_id":"contract-001","query":"#화학","limit":1})
}

#[test]
fn no_floating_point_budget_rounding() {
    for (s, ceil, floor) in [
        ("4.4999999", 4500000, 4499999),
        ("1e-7", 1, 0),
        ("2.7e-3", 2700, 2700),
        ("0", 0, 0),
        ("1.1234560000", 1123456, 1123456),
        ("4.5", 4500000, 4500000),
    ] {
        let x: Json = serde_json::from_str(s).unwrap();
        assert_eq!(micros(&x, true), Ok(ceil));
        assert_eq!(micros(&x, false), Ok(floor));
    }
    for x in [
        json!(-1),
        json!("4.5"),
        Json::Null,
        json!(true),
        json!(1e40),
    ] {
        assert!(micros(&x, true).is_err());
    }
}

#[test]
fn rejects_paid_ambiguous_or_unverified_accounts() {
    let d = Temp::new();
    for (path, val) in [
        ("/isPaying", json!(true)),
        ("/plan/id", json!("Personal")),
        ("/plan/tier", json!("SILVER")),
        ("/plan/isEnabled", Json::Null),
        ("/plan/monthlyBasePriceUsd", json!(0.0000001)),
        ("/plan/monthlyUsageCreditsUsd", json!(25)),
    ] {
        let mut a = Mock::new(json!(0));
        *a.user.pointer_mut(path).unwrap() = val;
        assert!(a.start(&d.store()).is_err());
        assert!(a.posts.is_empty());
    }
    for (path, val) in [
        ("/current/monthlyUsageUsd", json!(-1)),
        ("/current/monthlyUsageUsd", Json::Null),
        ("/limits/maxMonthlyUsageUsd", json!(5.1)),
        ("/monthlyUsageCycle/endAt", json!("2026-12-10T00:00:00Z")),
        ("/monthlyUsageCycle/startAt", json!("2025-01-02T00:00:00Z")),
        ("/current/activeActorJobCount", json!(1)),
    ] {
        let mut a = Mock::new(json!(0));
        *a.limits.pointer_mut(path).unwrap() = val;
        assert!(a.start(&d.store()).is_err());
        assert!(a.posts.is_empty());
    }
}

#[test]
fn exact_cap_and_outstanding_hold_survive_restart() {
    let d = Temp::new();
    let mut a = Mock::new(json!(4.4873));
    let r = a.start(&d.store()).unwrap();
    assert_eq!(r["actor_submitted"], true);
    assert_eq!(a.posts.len(), 1);
    let (path, body) = &a.posts[0];
    assert!(path.contains("maxTotalChargeUsd=0.002700&") && path.ends_with("build=0.0.914"));
    assert_eq!(
        body["directUrls"][0],
        "https://www.instagram.com/explore/tags/%ED%99%94%ED%95%99/"
    );
    assert_eq!(body["resultsLimit"], 1);
    assert_eq!(a.start(&d.store()).unwrap_err(), "DUPLICATE_REQUEST_ID");
    let mut other = job();
    other["request_id"] = json!("contract-002");
    assert_eq!(a.call(&d.store(), START, other).unwrap_err(), "MONTHLY_CAP");
    let r = a.credits(&d.store()).unwrap();
    assert_eq!(micros(&r["remaining_credits_usd"], false), Ok(512700));
    assert_eq!(micros(&r["reserved_usd"], false), Ok(2700));
    assert_eq!(micros(&r["joons_remaining_usd"], false), Ok(10000));
    assert_eq!(micros(&r["start_budget_usd"], false), Ok(0));
    assert_eq!(r["blocked"], true);
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn at_or_above_cap_and_subunit_residue_send_no_post() {
    for usage in [4.5, 4.5000001, 4.99, 4.499999, 4.4973001] {
        let d = Temp::new();
        let mut a = Mock::new(json!(usage));
        assert_eq!(a.start(&d.store()).unwrap_err(), "MONTHLY_CAP");
        assert!(a.posts.is_empty());
        let out = a.credits(&d.store()).unwrap();
        assert_eq!(out["blocked"], true);
        assert_eq!(out["ok"], true);
    }
    let d = Temp::new();
    let mut a = Mock::new(json!(2.0));
    a.limits["limits"]["maxMonthlyUsageUsd"] = json!(2.013);
    let mut q = job();
    q["limit"] = json!(2);
    assert_eq!(
        a.call(&d.store(), START, q).unwrap_err(),
        "INSUFFICIENT_JOONS_BUDGET"
    );
    assert!(a.posts.is_empty());
}

#[test]
fn failed_preflight_never_posts_and_timeout_never_retries() {
    for call in 1..=6 {
        let d = Temp::new();
        let mut a = Mock::new(json!(4.4873));
        a.fail = call;
        assert_eq!(a.start(&d.store()).unwrap_err(), "NETWORK");
        assert_eq!(a.posts.len(), usize::from(call == 6));
        let r = a.credits(&d.store()).unwrap();
        assert_eq!(r["blocked"], call == 6);
        if call == 6 {
            assert_eq!(a.start(&d.store()).unwrap_err(), "DUPLICATE_REQUEST_ID");
            assert_eq!(
                a.result(&d.store()).unwrap_err(),
                "SUBMISSION_UNCONFIRMED_DO_NOT_RETRY"
            );
            assert_eq!(a.posts.len(), 1);
        }
    }
}

#[test]
fn changing_account_balance_between_checks_blocks_post() {
    let d = Temp::new();
    let mut a = Mock::new(json!(0));
    a.change = Some(Mock::new(json!(4.5)).limits);
    assert_eq!(a.start(&d.store()).unwrap_err(), "PREFLIGHT_BLOCKED");
    assert!(a.posts.is_empty());
}

#[test]
fn changing_actor_pricing_identity_or_permissions_blocks_post() {
    let d = Temp::new();
    for (path, v) in [
        ("/username", json!("copy")),
        ("/actorPermissionLevel", json!("FULL_PERMISSIONS")),
        (
            "/pricingInfos/0/pricingModel",
            json!("PRICE_PER_DATASET_ITEM"),
        ),
        ("/pricingInfos/0/minimalMaxTotalChargeUsd", json!(0.5)),
        ("/pricingInfos/0/startedAt", json!("2030-01-02T00:00:00Z")),
        (
            "/taggedBuilds/latest/buildNumber",
            json!("latest&webhooks=bad"),
        ),
    ] {
        let mut a = Mock::new(json!(0));
        *a.metadata.pointer_mut(path).unwrap() = v;
        assert!(a.start(&d.store()).is_err());
        assert!(a.posts.is_empty());
    }
    let mut a = Mock::new(json!(0));
    a.metadata["pricingInfos"][0]["isPPEPlatformUsagePaidByUser"] = json!(true);
    assert!(a.start(&d.store()).is_err());
    assert!(a.posts.is_empty());
}

#[test]
fn result_polls_only_owned_runs_settles_once_and_does_not_double_count() {
    let d = Temp::new();
    let mut a = Mock::new(json!(3));
    assert_eq!(a.result(&d.store()).unwrap_err(), "UNKNOWN_REQUEST_ID");
    a.start(&d.store()).unwrap();
    a.run["status"] = json!("RUNNING");
    assert_eq!(a.result(&d.store()).unwrap()["pending"], true);
    a.run["status"] = json!("SUCCEEDED");
    a.run["userId"] = json!("ZZZZZZZZZZZZZZZZZ");
    assert!(a.result(&d.store()).is_err());
    a.run["userId"] = json!(USER);
    a.run["usageTotalUsd"] = json!(0.01);
    assert_eq!(a.result(&d.store()).unwrap_err(), "CHARGE_MISMATCH");
    a.run["usageTotalUsd"] = json!(0.0027);
    a.limits["current"]["monthlyUsageUsd"] = json!(3.0027);
    for _ in 0..2 {
        let out = a.result(&d.store()).unwrap();
        assert_eq!(out["result_count"], 1);
        assert_eq!(out["raw_body"][0]["caption"], "public");
        assert_eq!(micros(&out["joons_remaining_usd"], false), Ok(1497300));
        assert_eq!(micros(&out["reserved_usd"], false), Ok(0));
    }
    assert_eq!(a.posts.len(), 1);
}

fn google_job(usage: Json) -> (Mock, Json) {
    let mut a = Mock::new(usage);
    a.metadata["id"] = json!(G);
    a.metadata["name"] = json!("google-search-scraper");
    let p = &mut a.metadata["pricingInfos"][0];
    p["minimalMaxTotalChargeUsd"] = json!(0.5);
    p["pricingPerEvent"]["actorChargeEvents"] = json!({"search-page-scraped":{"eventTieredPricingUsd":{"FREE":{"tieredEventPriceUsd":0.0045}}}});
    p["pricingPerEvent"]["actorChargeEvents"]["apify-actor-start"] =
        json!({"eventPriceUsd":0.00005});
    a.run["actId"] = json!(G);
    a.run["chargedEventCounts"] = json!({"apify-actor-start":1,"search-page-scraped":1});
    a.run["accountedChargedEventCounts"] = a.run["chargedEventCounts"].clone();
    a.run["options"]["maxTotalChargeUsd"] = json!(0.5);
    let mut q = job();
    q["source"] = json!(GOOGLE);
    q["query"] = json!("polymer recycling");
    (a, q)
}

#[test]
fn google_uses_one_page_minimum_hold_and_releases_only_confirmed_difference() {
    let d = Temp::new();
    let (mut a, q) = google_job(json!(3.99));
    a.call(&d.store(), START, q).unwrap();
    assert_eq!(a.posts[0].1["maxPagesPerQuery"], 1);
    assert!(a.posts[0].0.contains("maxTotalChargeUsd=0.500000&"));
    assert_eq!(a.posts[0].1["maximumLeadsEnrichmentRecords"], 0);
    a.run["usageTotalUsd"] = Json::Null;
    assert_eq!(a.result(&d.store()).unwrap()["reservation_retained"], true);
    assert_eq!(a.credits(&d.store()).unwrap()["blocked"], true);
    a.run["usageTotalUsd"] = json!(0.00455);
    let out = a.result(&d.store()).unwrap();
    assert_eq!(micros(&out["joons_remaining_usd"], false), Ok(505450));
    assert_eq!(out["can_start"][GOOGLE], false);
    assert_eq!(out["can_start"][INSTAGRAM], true);
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn lock_corruption_missing_state_and_unwritable_reservation_fail_closed() {
    let d = Temp::new();
    let s = d.store();
    assert!(matches!(Store::acquire(&d.0), Err("BUDGET_BUSY")));
    let tmp = d.0.join("apify-budget-v1.tmp");
    fs::write(&tmp, b"").unwrap();
    let mut a = Mock::new(json!(0));
    assert_eq!(a.start(&s).unwrap_err(), "BUDGET_STORAGE_ERROR");
    assert!(a.posts.is_empty());
    fs::remove_file(tmp).unwrap();
    a.start(&s).unwrap();
    let f = d.0.join("apify-budget-v1.json");
    fs::write(&f, b"{").unwrap();
    assert!(a.credits(&s).is_err());
    fs::remove_file(f).unwrap();
    assert!(a.start(&s).is_err());
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn budget_uses_account_cycle_and_rejects_rollback_or_early_reset() {
    let d = Temp::new();
    let mut a = Mock::new(json!(4.4873));
    a.start(&d.store()).unwrap();
    let old = a.limits.clone();
    a.limits["monthlyUsageCycle"]["endAt"] = json!("2027-01-01T23:59:59Z");
    assert_eq!(a.credits(&d.store()).unwrap_err(), "BILLING_CYCLE_CONFLICT");
    a.limits = old.clone();
    a.now = timestamp(&json!("2027-01-02T23:59:00Z")).unwrap();
    let fresh = Temp::new();
    assert_eq!(a.start(&fresh.store()).unwrap_err(), "BILLING_CYCLE_END");
    a.limits["monthlyUsageCycle"] =
        json!({"startAt":"2027-01-03T00:00:00Z","endAt":"2027-02-02T23:59:59.999Z"});
    a.now = timestamp(&json!("2027-01-04T00:00:00Z")).unwrap();
    a.limits["current"]["monthlyUsageUsd"] = json!(0);
    a.start(&d.store()).unwrap();
    a.limits = old;
    a.now = timestamp(&json!("2026-12-30T00:00:00Z")).unwrap();
    assert!(a.credits(&d.store()).is_err());
    let acct = Account::parse(&a.user, &a.limits, a.now).unwrap();
    assert_eq!(acct.limit, CAP);
}

#[test]
fn cannot_reopen_cap_with_a_lower_cached_reading_or_changed_run_limits() {
    let d = Temp::new();
    let mut a = Mock::new(json!(4.5));
    assert_eq!(a.credits(&d.store()).unwrap()["blocked"], true);
    a.limits["current"]["monthlyUsageUsd"] = json!(0);
    assert_eq!(a.start(&d.store()).unwrap_err(), "MONTHLY_CAP");
    assert!(a.posts.is_empty());

    let d = Temp::new();
    a.run["options"]["maxTotalChargeUsd"] = json!(1);
    assert_eq!(a.start(&d.store()).unwrap_err(), "UNVERIFIED_ACTOR_RUN");
    let r = a.credits(&d.store()).unwrap();
    assert_eq!(r["block_reason"], "BUDGET_REVIEW_REQUIRED");
    let mut other = job();
    other["request_id"] = json!("contract-002");
    assert_eq!(
        a.call(&d.store(), START, other).unwrap_err(),
        "BUDGET_REVIEW_REQUIRED"
    );
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn finished_google_run_does_not_release_a_startup_only_charge() {
    let d = Temp::new();
    let (mut a, q) = google_job(json!(1.0));
    a.call(&d.store(), START, q).unwrap();
    // The first live SUCCEEDED snapshot had only the startup event.
    for (charged, accounted, usd) in [
        (0, 0, 0.00005),
        (1, 0, 0.00005),
        (1, 1, 0.00005),
        (1, 0, 0.00455),
    ] {
        a.run["chargedEventCounts"]["search-page-scraped"] = json!(charged);
        a.run["accountedChargedEventCounts"]["search-page-scraped"] = json!(accounted);
        a.run["usageTotalUsd"] = json!(usd);
        let out = a.result(&d.store()).unwrap();
        assert_eq!(out["status"], "SUCCEEDED");
        assert_eq!(out["pending"], false);
        assert_eq!(out["result_count"], 1);
        assert_eq!(out["reserved_usd"], 0.5);
        assert_eq!(out["settlement_pending"], true);
        assert_eq!(out["charge_verified"], false);
        assert!(out.get("run_charge_usd").is_none());
        assert_eq!(a.credits(&d.store()).unwrap()["reserved_usd"], 0.5);
    }
    a.run["accountedChargedEventCounts"]["search-page-scraped"] = json!(1);
    a.run["usageTotalUsd"] = serde_json::from_str("0.004549999999999999").unwrap();
    for _ in 0..2 {
        let out = a.result(&d.store()).unwrap();
        assert_eq!(out["reserved_usd"], 0.0);
        assert_eq!(out["settlement_pending"], false);
        assert_eq!(out["charge_verified"], true);
        assert_eq!(micros(&out["run_charge_usd"], true), Ok(4550));
        assert_eq!(micros(&out["joons_remaining_usd"], false), Ok(3495450));
    }
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn transfer_headroom_protects_both_preflights_and_the_last_job() {
    for usage in [4.4973, 4.4873001, 4.49] {
        let d = Temp::new();
        let mut a = Mock::new(json!(usage));
        let out = a.credits(&d.store()).unwrap();
        assert_eq!(out["blocked"], true);
        assert_eq!(out["can_start"][INSTAGRAM], false);
        assert!(a.start(&d.store()).is_err());
        assert!(a.posts.is_empty());
    }
    let d = Temp::new();
    let (mut a, q) = google_job(json!(3.99));
    assert_eq!(a.credits(&d.store()).unwrap()["can_start"][GOOGLE], true);
    a.change = Some(Mock::new(json!(3.990001)).limits);
    a.calls = 0;
    assert!(a.call(&d.store(), START, q).is_err());
    assert!(a.posts.is_empty());
}

#[test]
fn unresolved_instagram_event_cost_stays_reserved_until_all_results_are_counted() {
    let d = Temp::new();
    let mut a = Mock::new(json!(0));
    let mut args = job();
    args["limit"] = json!(3);
    a.run["options"]["maxTotalChargeUsd"] = json!(0.0081);
    a.rows = json!([{"caption":"a"},{"caption":"b"}]);
    a.call(&d.store(), START, args).unwrap();
    let out = a.result(&d.store()).unwrap();
    assert_eq!(out["settlement_pending"], true);
    assert_eq!(out["result_count"], 2);
    a.run["chargedEventCounts"]["result"] = json!(2);
    a.run["accountedChargedEventCounts"]["result"] = json!(2);
    a.run["usageTotalUsd"] = json!(0.0054);
    let out = a.result(&d.store()).unwrap();
    assert_eq!(out["settlement_pending"], false);
    assert_eq!(micros(&out["joons_remaining_usd"], false), Ok(4494600));
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn changed_google_start_price_and_unexpected_charges_fail_closed() {
    let d = Temp::new();
    let (mut a, q) = google_job(json!(0));
    let startup =
        "/pricingInfos/0/pricingPerEvent/actorChargeEvents/apify-actor-start/eventPriceUsd";
    *a.metadata.pointer_mut(startup).unwrap() = json!(0.0000501);
    assert_eq!(
        a.call(&d.store(), START, q.clone()).unwrap_err(),
        "ACTOR_POLICY_CHANGED"
    );
    assert!(a.posts.is_empty());
    let (mut a, _) = google_job(json!(0));
    a.call(&d.store(), START, q).unwrap();
    a.run["usageTotalUsd"] = json!(0.00455);
    a.run["chargedEventCounts"]["unexpected"] = json!(1);
    assert_eq!(a.result(&d.store()).unwrap()["reservation_retained"], true);
    a.run["chargedEventCounts"]["unexpected"] = json!(0);
    assert_eq!(a.result(&d.store()).unwrap()["reservation_retained"], false);
    a.run["usageTotalUsd"] = json!(0.006);
    assert_eq!(a.result(&d.store()).unwrap_err(), "CHARGE_MISMATCH");
    assert_eq!(
        a.credits(&d.store()).unwrap()["block_reason"],
        "BUDGET_REVIEW_REQUIRED"
    );
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn hashtag_metadata_is_not_a_post_and_retains_the_reported_volume() {
    let d = Temp::new();
    let mut a = Mock::new(json!(0));
    a.start(&d.store()).unwrap();
    a.rows = json!([{"url":"https://www.instagram.com/explore/tags/nature",
        "name":"nature", "searchTerm":"#nature", "postsCount":857368458}]);
    let out = a.result(&d.store()).unwrap();
    assert_eq!(out["post_count"], 0);
    assert_eq!(out["hashtag_count"], 1);
    assert_eq!(out["result_kind"], "hashtag_metadata");
    assert_eq!(out["partial"], true);
    assert_eq!(out["raw_body"][0]["postsCount"], 857368458);
    assert_eq!(out["charge_verified"], true);
    assert_eq!(a.posts.len(), 1);
}

#[test]
fn hashtag_requests_point_only_to_one_validated_tag_and_classify_public_posts() {
    let d = Temp::new();
    let mut a = Mock::new(json!(0));
    let mut request = job();
    request["query"] = json!("#nature");
    a.call(&d.store(), START, request).unwrap();
    let body = &a.posts[0].1;
    assert_eq!(
        body["directUrls"],
        json!(["https://www.instagram.com/explore/tags/nature/"])
    );
    assert!(body.get("search").is_none());
    assert_eq!(body["resultsType"], "posts");
    for invalid in ["a/b", "%2F", "##foo", "..", "test?query", "@name", "a b"] {
        let mut q = job();
        q["query"] = json!(invalid);
        assert!(validate(START, &q).is_err());
    }
    for path in ["p", "reel"] {
        a.rows = json!([{"url":format!("https://www.instagram.com/{path}/x_Alpha-2/"),"shortCode":"x_Alpha-2"}]);
        let out = a.result(&d.store()).unwrap();
        assert_eq!(out["post_count"], 1);
        assert_eq!(out["result_kind"], "posts");
        assert_eq!(out["partial"], false);
    }
    for url in [
        "https://instagram.com.fake.example/p/abc/",
        "https://instagram.com@evil.example/p/abc/",
        "https://instagram.com/p/",
        "https://instagram.com/p/id/extra/",
    ] {
        a.rows = json!([{"url":url}]);
        let out = a.result(&d.store()).unwrap();
        assert_eq!(out["post_count"], 0);
        assert_eq!(out["partial"], true);
    }
    assert_eq!(a.posts.len(), 1);
}
