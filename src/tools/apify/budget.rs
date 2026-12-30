//! One durable ledger for the Seattle service account, independent of release and token.
use super::{CAP, Checked, GOOGLE, INSTAGRAM, Json, json, valid_request_id};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const INVALID: &str = "BUDGET_STATE_INVALID";
const STORAGE: &str = "BUDGET_STORAGE_ERROR";
const MAX_LEDGER_BYTES: u64 = 2_000_000;
const SCALE: u64 = 1_000_000;
pub const INSTAGRAM_UNIT: u64 = 2_700;
pub const GOOGLE_MIN: u64 = 500_000;
// One shared cent inside the cap for lagging external-transfer charges.
// At the Free rate of USD 0.20/GB this covers about 50 MB. It is not a fee.
const TRANSFER_MARGIN: u64 = 10_000;
const RESET_GUARD_MS: i64 = 600_000;

pub fn amount(n: u64) -> Json {
    serde_json::from_str(&format!("{}.{:06}", n / SCALE, n % SCALE)).expect("fixed-point USD")
}

// Parse the provider's JSON number without rounding a charge down or a limit up.
pub fn micros(value: &Json, charge: bool) -> Checked<u64> {
    const BAD: &str = "INVALID_USD";
    let raw = value.as_number().ok_or(BAD)?.to_string();
    if raw.starts_with('-') {
        return Err(BAD);
    }
    let (mantissa, exponent) = match raw.split_once(['e', 'E']) {
        Some((n, e)) => (
            n,
            e.parse::<i32>()
                .ok()
                .filter(|e| (-100..=100).contains(e))
                .ok_or(BAD)?,
        ),
        None => (raw.as_str(), 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let split = i32::try_from(whole.len()).map_err(|_| BAD)? + exponent + 6;
    if digits.len() > 128 || split > 17 {
        return Err(BAD);
    }
    let split = split.max(0) as usize;
    let (prefix, rest) = digits.split_at(split.min(digits.len()));
    let n = if prefix.is_empty() {
        0
    } else {
        prefix.parse::<u64>().map_err(|_| BAD)?
    };
    Ok(n * 10u64.pow(split.saturating_sub(digits.len()) as u32)
        + u64::from(charge && rest.bytes().any(|b| b != b'0')))
}

pub fn timestamp(v: &Json) -> Checked<i64> {
    v.as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis())
        .ok_or("INVALID_TIMESTAMP")
}

pub fn provider_id(value: &Json) -> Checked<&str> {
    value
        .as_str()
        .filter(|s| s.len() == 17 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        .ok_or("INVALID_PROVIDER_ID")
}

#[derive(Debug)]
pub struct Account {
    id: String,
    start: i64,
    pub end: i64,
    pub used: u64,
    pub limit: u64,
    pub active: u64,
    credits: u64,
    cycle: Json,
}

pub fn check_plan(user: &Json) -> Checked<()> {
    let p = &user["plan"];
    if user["isPaying"] != false
        || p["tier"] != "FREE"
        || !p["id"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("free"))
        || p["isEnabled"] != true
        || p.get("isPayingCustomer").is_some_and(|b| b != false)
        || micros(&p["monthlyBasePriceUsd"], true)? != 0
    {
        return Err("APIFY_FREE_PLAN_REQUIRED");
    }
    provider_id(&user["id"])?;
    Ok(())
}

impl Account {
    pub fn parse(user: &Json, limits: &Json, now: i64) -> Checked<Self> {
        check_plan(user)?;
        let credits = micros(&user["plan"]["monthlyUsageCreditsUsd"], false)?;
        let max = micros(&limits["limits"]["maxMonthlyUsageUsd"], false)?;
        let used = micros(&limits["current"]["monthlyUsageUsd"], true)?;
        let active = limits["current"]["activeActorJobCount"]
            .as_u64()
            .ok_or("INVALID_LIMITS")?;
        let cycle = &limits["monthlyUsageCycle"];
        let start = timestamp(&cycle["startAt"])?;
        let end = timestamp(&cycle["endAt"])?;
        if now < start || now >= end || end - start > 32 * 86_400_000 || start < 0 {
            return Err("INVALID_BILLING_CYCLE");
        }
        if max > credits || credits == 0 || credits > 5 * SCALE {
            return Err("APIFY_FREE_LIMIT_UNVERIFIED");
        }
        Ok(Self {
            id: provider_id(&user["id"])?.to_owned(),
            start,
            end,
            active,
            used,
            limit: CAP.min(max).min(credits),
            credits,
            cycle: cycle.clone(),
        })
    }

    pub fn report(&self, ledger: &Ledger, now: i64, out: &mut Json) -> Checked<u64> {
        let held = ledger.held()?;
        let available = self.limit.saturating_sub(
            self.used
                .max(ledger.high_water)
                .max(ledger.spent)
                .saturating_add(held),
        );
        let start_budget = available.saturating_sub(TRANSFER_MARGIN);
        let reason = if ledger.suspended {
            Some("BUDGET_REVIEW_REQUIRED")
        } else if start_budget < INSTAGRAM_UNIT {
            Some("MONTHLY_CAP")
        } else if self.active > 0 {
            Some("ACCOUNT_BUSY")
        } else if now + RESET_GUARD_MS >= self.end {
            Some("BILLING_CYCLE_END")
        } else {
            None
        };
        out["plan"] = json!("FREE");
        out["source_api"] = json!("https://api.apify.com/v2/users/me/limits");
        out["checked_at_unix_ms"] = json!(now);
        out["billing_cycle"] = json!({"startAt":self.cycle["startAt"],"endAt":self.cycle["endAt"]});
        out["monthly_credits_usd"] = amount(self.credits);
        out["usage_usd"] = amount(self.used);
        out["remaining_credits_usd"] = amount(self.credits.saturating_sub(self.used));
        out["effective_cap_usd"] = amount(self.limit);
        out["reserved_usd"] = amount(held);
        out["joons_remaining_usd"] = amount(available);
        out["transfer_margin_usd"] = amount(TRANSFER_MARGIN.min(available));
        out["start_budget_usd"] = amount(start_budget);
        out["peak_observed_usage_usd"] = amount(ledger.high_water);
        out["active_jobs"] = json!(self.active);
        out["blocked"] = json!(reason.is_some());
        out["block_reason"] = json!(reason);
        out["can_start"] = json!({
            "google":reason.is_none() && start_budget>=GOOGLE_MIN,
            "instagram_hashtag":reason.is_none() && start_budget>=INSTAGRAM_UNIT
        });
        Ok(start_budget)
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub source: String,
    pub limit: u64,
    pub hold: u64,
    pub run: Option<String>,
    pub actual: Option<u64>,
}
impl Job {
    pub fn cost(source: &str, limit: u64) -> Checked<u64> {
        match source {
            GOOGLE if limit == 1 => Ok(GOOGLE_MIN),
            INSTAGRAM if (1..=10).contains(&limit) => Ok(INSTAGRAM_UNIT * limit),
            _ => Err(INVALID),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    version: u32,
    account: String,
    start: i64,
    end: i64,
    pub spent: u64,
    pub high_water: u64,
    pub suspended: bool,
    pub jobs: BTreeMap<String, Job>,
}
impl Ledger {
    fn new(a: &Account) -> Self {
        Self {
            version: 1,
            account: a.id.clone(),
            start: a.start,
            end: a.end,
            spent: a.used,
            high_water: 0,
            suspended: false,
            jobs: BTreeMap::new(),
        }
    }
    fn held(&self) -> Checked<u64> {
        self.jobs
            .values()
            .filter(|j| j.actual.is_none())
            .try_fold(0u64, |v, j| v.checked_add(j.hold).ok_or(INVALID))
    }
    fn validate(&self, a: &Account) -> Checked<()> {
        if self.version != 1
            || self.account != a.id
            || self.start < 0
            || self.end <= self.start
            || self.jobs.len() > 5000
        {
            return Err(INVALID);
        }
        let mut total = 0u64;
        let mut runs = std::collections::HashSet::new();
        for (id, j) in &self.jobs {
            if !valid_request_id(id) || Job::cost(&j.source, j.limit)? != j.hold {
                return Err(INVALID);
            }
            if let Some(run) = &j.run {
                provider_id(&json!(run))?;
                if !runs.insert(run) {
                    return Err(INVALID);
                }
            }
            if let Some(actual) = j.actual {
                if j.run.is_none() || actual > j.hold {
                    return Err(INVALID);
                }
                total = total.checked_add(actual).ok_or(INVALID)?;
            }
        }
        if total > self.spent || total + self.held()? > CAP {
            return Err(INVALID);
        }
        Ok(())
    }
}

// Lock the directory inode, not the JSON file replaced by atomic rename. A missing
// file after initialization is a fault, never an opportunity to reset the budget.
pub struct Store {
    dir: File,
    folder: PathBuf,
    owner: u32,
}
impl Drop for Store {
    fn drop(&mut self) {
        // Release our transaction explicitly. A concurrently spawned child
        // can briefly retain a copy of the file description until exec.
        // Closing the descriptor still provides the usual fallback.
        let _ = self.dir.unlock();
    }
}

impl Store {
    pub fn acquire(folder: &Path) -> Checked<Self> {
        let meta = fs::symlink_metadata(folder).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "NOT_CONFIGURED"
            } else {
                STORAGE
            }
        })?;
        if !meta.is_dir() || meta.mode() & 0o077 != 0 {
            return Err(STORAGE);
        }
        let dir = File::open(folder).map_err(|_| STORAGE)?;
        let opened = dir.metadata().map_err(|_| STORAGE)?;
        if (meta.ino(), meta.dev()) != (opened.ino(), opened.dev()) {
            return Err(STORAGE);
        }
        dir.try_lock().map_err(|_| "BUDGET_BUSY")?;
        Ok(Self {
            dir,
            folder: folder.into(),
            owner: meta.uid(),
        })
    }
    pub fn key(&self) -> Checked<String> {
        let path = self.folder.join("apify.key");
        let key = super::super::academic::read_private_file(&path)?;
        let m = fs::symlink_metadata(path).map_err(|_| "CREDENTIAL_INVALID")?;
        if m.uid() != self.owner
            || m.nlink() != 1
            || !key.starts_with("apify_api_")
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || key.len() < 22
        {
            return Err("CREDENTIAL_INVALID");
        }
        Ok(key)
    }
    fn state(&self) -> PathBuf {
        self.folder.join("apify-budget-v1.json")
    }
    fn marker(&self) -> PathBuf {
        self.folder.join("apify-budget-v1.initialized")
    }
    pub fn load(&self, a: &Account) -> Checked<Ledger> {
        let path = self.state();
        let m = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && fs::symlink_metadata(self.marker())
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(Ledger::new(a));
            }
            _ => return Err(INVALID),
        };
        if !m.is_file()
            || m.mode() & 0o077 != 0
            || m.nlink() != 1
            || m.uid() != self.owner
            || m.len() > MAX_LEDGER_BYTES
        {
            return Err(INVALID);
        }
        let ledger: Ledger =
            serde_json::from_slice(&fs::read(path).map_err(|_| STORAGE)?).map_err(|_| INVALID)?;
        ledger.validate(a)?;
        if ledger.start == a.start && ledger.end == a.end {
            return Ok(ledger);
        }
        if ledger.end > a.start || ledger.start >= a.start {
            return Err("BILLING_CYCLE_CONFLICT");
        }
        Ok(Ledger::new(a))
    }
    pub fn observe(&self, a: &Account, ledger: &mut Ledger) -> Checked<()> {
        // A stale low reading in the same cycle cannot undo a previously observed limit.
        if a.used > ledger.high_water {
            ledger.high_water = a.used;
            self.save(a, ledger)?;
        }
        Ok(())
    }
    pub fn save(&self, a: &Account, ledger: &Ledger) -> Checked<()> {
        ledger.validate(a)?;
        let bytes = serde_json::to_vec(ledger).map_err(|_| STORAGE)?;
        if bytes.len() as u64 > MAX_LEDGER_BYTES {
            return Err(STORAGE);
        }
        let tmp = self.folder.join("apify-budget-v1.tmp");
        let create = |path: &Path| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
        };
        let mut file = create(&tmp).map_err(|_| STORAGE)?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&tmp, self.state()))
            .map_err(|_| STORAGE)?;
        match create(&self.marker()) {
            Ok(f) => f.sync_all().map_err(|_| STORAGE)?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            _ => return Err(STORAGE),
        }
        self.dir.sync_all().map_err(|_| STORAGE)
    }
}

#[test]
fn duplicated_handle_cannot_extend_a_completed_budget_operation() {
    // The kernel can duplicate a file description while an unrelated child
    // is starting. Its close-on-exec copy may outlive our transaction.
    use std::os::unix::fs::DirBuilderExt;
    let d = std::env::temp_dir().join(format!("apify-lock-test-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&d).unwrap();
    let store = Store::acquire(&d).unwrap();
    let copy = store.dir.try_clone().unwrap();
    assert!(matches!(Store::acquire(&d), Err("BUDGET_BUSY")));
    drop(store);
    let next = Store::acquire(&d);
    drop(copy);
    fs::remove_dir(&d).unwrap();
    assert!(next.is_ok());
}
