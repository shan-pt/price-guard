//! # Price Guard
//!
//! A shared Soroban contract that turns several oracle feeds into ONE price you can act on — or a
//! clear refusal.
//!
//! For each configured asset it reads up to [`MAX_FEEDS`] oracle feeds that speak DIFFERENT
//! interfaces — SEP-40 (Reflector-style `lastprice` / `decimals`), Chainlink Data Feeds
//! (`latest_round(data_id, decimals)`, `I256` answer) and RedStone per-asset price feeds
//! (`read_price_and_timestamp`, `U256` price, ms timestamps) — normalises every answer to one
//! decimal scale and to seconds, drops
//! answers that are missing, failing, stale, from the future or non-positive, takes the median, and
//! then either rejects or drops sources that deviate too far from that median.
//!
//! Two read paths:
//! * [`PriceGuard::price`] — for consumer contracts. Returns the guarded price or fails with a
//!   [`GuardError`], so a consumer can never act on an unsafe price by accident.
//! * [`PriceGuard::check`] — returns `Safe(..)` or `Rejected(..)` *without failing*, and emits an
//!   event either way. Because the invocation succeeds, a `rejected` event sent in a real
//!   transaction is kept on-chain (events from a failing invocation are discarded), which gives a
//!   public log of refused prices.
//! * [`PriceGuard::inspect`] — every raw reading and why it was kept or dropped (for dashboards).
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, BytesN, Env,
    Symbol, Vec, I256, U256,
};

#[cfg(test)]
mod proptests;
#[cfg(test)]
mod test;
#[cfg(test)]
mod test_multi;

/// Maximum number of feeds per asset (bounds gas and keeps the median on a fixed-size array).
pub const MAX_FEEDS: u32 = 8;
/// Maximum output decimals (10^18 still leaves plenty of i128 headroom).
pub const MAX_DECIMALS: u32 = 18;
/// A feed timestamp may be at most this many seconds ahead of the ledger clock (clock skew).
pub const MAX_FUTURE_SKEW_SECS: u64 = 60;
/// Upper bound for `max_age_secs` (1 day), so staleness checks can't be switched off by config.
pub const MAX_AGE_LIMIT_SECS: u64 = 86_400;

const DAY_LEDGERS: u32 = 17_280; // ~5 s per ledger
const INSTANCE_BUMP: u32 = 30 * DAY_LEDGERS;
const INSTANCE_THRESHOLD: u32 = INSTANCE_BUMP - DAY_LEDGERS;
const CONFIG_BUMP: u32 = 30 * DAY_LEDGERS;
const CONFIG_THRESHOLD: u32 = CONFIG_BUMP - DAY_LEDGERS;

// ------------------------------------------------------------------------------------------
// SEP-40 interface (what Reflector exposes). Same type shapes, so values decode identically.
// ------------------------------------------------------------------------------------------

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[allow(dead_code)]
#[soroban_sdk::contractclient(name = "Sep40Client")]
pub trait Sep40 {
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
    fn decimals(env: Env) -> u32;
}

// ------------------------------------------------------------------------------------------
// Chainlink Data Feeds proxy on Stellar (read-only subset). Field names match Chainlink's
// `Round` struct, so values decode identically. Source: chainlink-stellar
// `contracts/common/interfaces/src/data_feeds_proxy.rs`. Answers are `I256`, timestamps seconds.
// ------------------------------------------------------------------------------------------

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainlinkRound {
    pub answer: I256,
    pub round_id: u64,
    pub timestamp: u64,
}

#[allow(dead_code)]
#[soroban_sdk::contractclient(name = "ChainlinkProxyClient")]
pub trait ChainlinkProxy {
    fn latest_round(env: Env, data_id: BytesN<32>, decimals: u32) -> ChainlinkRound;
}

/// Precision we request from Chainlink (feeds are stored at 18 decimals).
pub const CHAINLINK_DECIMALS: u32 = 18;

// ------------------------------------------------------------------------------------------
// RedStone per-asset price feed on Stellar (read-only subset). Source: redstone-oracles-monorepo
// `packages/stellar-connector/stellar/contracts/redstone-price-feed`. Price is `U256`;
// the timestamp is RedStone's package timestamp in MILLISECONDS (set `timestamp_ms: true`).
// ------------------------------------------------------------------------------------------

#[allow(dead_code)]
#[soroban_sdk::contractclient(name = "RedStoneFeedClient")]
pub trait RedStoneFeed {
    fn read_price_and_timestamp(env: Env) -> (U256, u64);
    fn decimals(env: Env) -> u64;
}

// ------------------------------------------------------------------------------------------
// Types
// ------------------------------------------------------------------------------------------

/// Which oracle interface a feed speaks, plus what that interface needs to find the asset.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Source {
    /// SEP-40 oracle (Reflector, RedStone's SEP-40 contract, ...): how THAT oracle names the asset,
    /// e.g. `Other("BTC")` or `Stellar(<SAC address>)`.
    Sep40(Asset),
    /// Chainlink Data Feeds proxy: the 32-byte feed ID (`data_id`).
    Chainlink(BytesN<32>),
    /// RedStone per-asset price feed contract (one contract per asset, no argument).
    RedStone,
}

/// One oracle feed for an asset.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Feed {
    /// The oracle contract.
    pub oracle: Address,
    /// Interface + asset key for that oracle.
    pub source: Source,
    /// `true` if this oracle reports timestamps in milliseconds instead of seconds
    /// (RedStone: `true`; Reflector and Chainlink: `false`).
    pub timestamp_ms: bool,
}

/// Per-asset guard settings. Validated by [`PriceGuard::set_asset`].
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetConfig {
    pub feeds: Vec<Feed>,
    /// Readings older than this (seconds, vs. ledger time) are dropped as stale.
    pub max_age_secs: u64,
    /// Max distance of a source from the median, in basis points (1..=10000).
    pub max_deviation_bps: u32,
    /// Minimum number of usable sources, else the price is rejected (1..=feeds.len()).
    pub min_sources: u32,
    /// `false`: any deviating source rejects the price. `true`: deviating sources are dropped and
    /// the median is recomputed from the rest (still subject to `min_sources`).
    pub drop_outliers: bool,
    /// Decimals of the returned price.
    pub decimals: u32,
}

/// A price that passed every check.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardedPrice {
    pub price: i128,
    pub decimals: u32,
    /// The OLDEST timestamp among the sources used (conservative), in seconds.
    pub timestamp: u64,
    pub sources_used: u32,
}

/// Why a price was refused (the numeric value of a [`GuardError`]).
/// `fresh_sources` = readings that passed the freshness/validity checks (including outliers);
/// `outliers` = how many of those were too far from the median.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rejection {
    pub reason: u32,
    pub fresh_sources: u32,
    pub outliers: u32,
}

/// Result of [`PriceGuard::check`].
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PriceCheck {
    Safe(GuardedPrice),
    Rejected(Rejection),
}

/// Status of one source reading (see [`PriceGuard::inspect`]).
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum SourceStatus {
    Used = 0,
    /// The oracle call failed or the oracle has no price for this asset.
    Missing = 1,
    Stale = 2,
    FutureTimestamp = 3,
    /// Price <= 0, or it could not be scaled to the output decimals without overflow.
    Invalid = 4,
    /// Too far from the median.
    Outlier = 5,
}

/// Interface of a reading's oracle: 0 = SEP-40, 1 = Chainlink, 2 = RedStone.
pub const KIND_SEP40: u32 = 0;
pub const KIND_CHAINLINK: u32 = 1;
pub const KIND_REDSTONE: u32 = 2;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceReading {
    pub oracle: Address,
    /// [`KIND_SEP40`], [`KIND_CHAINLINK`] or [`KIND_REDSTONE`] (for dashboards).
    pub kind: u32,
    pub status: SourceStatus,
    /// Price as reported by the oracle (0 if missing).
    pub raw_price: i128,
    /// Price scaled to the config's decimals (0 if missing/invalid).
    pub price: i128,
    /// Timestamp in seconds (0 if missing).
    pub timestamp: u64,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum GuardError {
    UnknownAsset = 1,
    Paused = 2,
    NotEnoughSources = 3,
    Deviation = 4,
    InvalidConfig = 5,
    NoPendingAdmin = 6,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    PendingAdmin,
    Paused,
    Asset(Symbol),
}

// ------------------------------------------------------------------------------------------
// Events
// ------------------------------------------------------------------------------------------

#[contractevent(topics = ["guard", "rejected"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceRejected {
    #[topic]
    pub asset: Symbol,
    pub reason: u32,
    pub fresh_sources: u32,
    pub outliers: u32,
}

#[contractevent(topics = ["guard", "safe"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceSafe {
    #[topic]
    pub asset: Symbol,
    pub price: i128,
    pub decimals: u32,
    pub timestamp: u64,
    pub sources_used: u32,
}

#[contractevent(topics = ["guard", "config_set"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigSet {
    #[topic]
    pub asset: Symbol,
    pub feeds: u32,
}

#[contractevent(topics = ["guard", "config_removed"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigRemoved {
    #[topic]
    pub asset: Symbol,
}

#[contractevent(topics = ["guard", "admin_proposed"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminProposed {
    pub new_admin: Address,
}

#[contractevent(topics = ["guard", "admin_changed"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminChanged {
    pub new_admin: Address,
}

#[contractevent(topics = ["guard", "paused"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PausedSet {
    pub paused: bool,
}

// ------------------------------------------------------------------------------------------
// Contract
// ------------------------------------------------------------------------------------------

#[contract]
pub struct PriceGuard;

#[contractimpl]
impl PriceGuard {
    /// Runs once at deploy time (no separate, front-runnable `init`).
    pub fn __constructor(env: Env, admin: Address) {
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::Paused, &false);
        bump_instance(&env);
    }

    // ---------------- admin ----------------

    pub fn admin(env: Env) -> Address {
        read_admin(&env)
    }

    /// Step 1 of 2: current admin proposes a new admin.
    pub fn propose_admin(env: Env, new_admin: Address) {
        read_admin(&env).require_auth();
        env.storage()
            .instance()
            .set(&DataKey::PendingAdmin, &new_admin);
        bump_instance(&env);
        AdminProposed { new_admin }.publish(&env);
    }

    /// Step 2 of 2: the proposed admin accepts (must sign).
    pub fn accept_admin(env: Env) -> Result<(), GuardError> {
        let pending: Address = env
            .storage()
            .instance()
            .get(&DataKey::PendingAdmin)
            .ok_or(GuardError::NoPendingAdmin)?;
        pending.require_auth();
        env.storage().instance().set(&DataKey::Admin, &pending);
        env.storage().instance().remove(&DataKey::PendingAdmin);
        bump_instance(&env);
        AdminChanged { new_admin: pending }.publish(&env);
        Ok(())
    }

    /// Emergency switch: while paused, every price is refused.
    pub fn set_paused(env: Env, paused: bool) {
        read_admin(&env).require_auth();
        env.storage().instance().set(&DataKey::Paused, &paused);
        bump_instance(&env);
        PausedSet { paused }.publish(&env);
    }

    pub fn is_paused(env: Env) -> bool {
        is_paused(&env)
    }

    /// Add or replace the config for `asset_id` (e.g. `"XLM"`). Validated; admin only.
    pub fn set_asset(env: Env, asset_id: Symbol, config: AssetConfig) -> Result<(), GuardError> {
        read_admin(&env).require_auth();
        validate_config(&config)?;
        let key = DataKey::Asset(asset_id.clone());
        env.storage().persistent().set(&key, &config);
        env.storage()
            .persistent()
            .extend_ttl(&key, CONFIG_THRESHOLD, CONFIG_BUMP);
        bump_instance(&env);
        ConfigSet {
            asset: asset_id,
            feeds: config.feeds.len(),
        }
        .publish(&env);
        Ok(())
    }

    pub fn remove_asset(env: Env, asset_id: Symbol) -> Result<(), GuardError> {
        read_admin(&env).require_auth();
        let key = DataKey::Asset(asset_id.clone());
        if !env.storage().persistent().has(&key) {
            return Err(GuardError::UnknownAsset);
        }
        env.storage().persistent().remove(&key);
        bump_instance(&env);
        ConfigRemoved { asset: asset_id }.publish(&env);
        Ok(())
    }

    /// Quick incident response: drop one oracle from an asset's feeds (e.g. an oracle that traps,
    /// burns budget or was archived — those failures can't be caught, see SECURITY.md).
    /// The remaining config must still be valid (`min_sources` <= remaining feeds).
    pub fn remove_feed(env: Env, asset_id: Symbol, oracle: Address) -> Result<(), GuardError> {
        read_admin(&env).require_auth();
        let mut config = read_config(&env, &asset_id)?;
        let idx = config
            .feeds
            .iter()
            .position(|f| f.oracle == oracle)
            .ok_or(GuardError::InvalidConfig)?;
        config.feeds.remove(idx as u32);
        validate_config(&config)?;
        let key = DataKey::Asset(asset_id.clone());
        env.storage().persistent().set(&key, &config);
        env.storage()
            .persistent()
            .extend_ttl(&key, CONFIG_THRESHOLD, CONFIG_BUMP);
        bump_instance(&env);
        ConfigSet {
            asset: asset_id,
            feeds: config.feeds.len(),
        }
        .publish(&env);
        Ok(())
    }

    pub fn get_asset(env: Env, asset_id: Symbol) -> Result<AssetConfig, GuardError> {
        read_config(&env, &asset_id)
    }

    // ---------------- reads ----------------

    /// For consumer contracts: the guarded price, or an error (the whole call fails).
    pub fn price(env: Env, asset_id: Symbol) -> Result<GuardedPrice, GuardError> {
        let config = read_config(&env, &asset_id)?;
        if is_paused(&env) {
            return Err(GuardError::Paused);
        }
        evaluate(&env, &config).1
    }

    /// Never fails for a known asset: returns `Safe` or `Rejected` and emits an event.
    /// Send it as a transaction to leave a public record; simulate it for a free read.
    pub fn check(env: Env, asset_id: Symbol) -> Result<PriceCheck, GuardError> {
        let config = read_config(&env, &asset_id)?;
        let outcome = if is_paused(&env) {
            Err((GuardError::Paused, 0, 0))
        } else {
            let (readings, result) = evaluate(&env, &config);
            let outliers = count_status(&readings, SourceStatus::Outlier);
            let fresh = count_status(&readings, SourceStatus::Used) + outliers;
            result.map_err(|e| (e, fresh, outliers))
        };
        Ok(match outcome {
            Ok(p) => {
                PriceSafe {
                    asset: asset_id,
                    price: p.price,
                    decimals: p.decimals,
                    timestamp: p.timestamp,
                    sources_used: p.sources_used,
                }
                .publish(&env);
                PriceCheck::Safe(p)
            }
            Err((e, fresh, outliers)) => {
                PriceRejected {
                    asset: asset_id,
                    reason: e as u32,
                    fresh_sources: fresh,
                    outliers,
                }
                .publish(&env);
                PriceCheck::Rejected(Rejection {
                    reason: e as u32,
                    fresh_sources: fresh,
                    outliers,
                })
            }
        })
    }

    /// Every source reading and why it was used or dropped (for dashboards and debugging).
    pub fn inspect(env: Env, asset_id: Symbol) -> Result<Vec<SourceReading>, GuardError> {
        let config = read_config(&env, &asset_id)?;
        Ok(evaluate(&env, &config).0)
    }
}

// ------------------------------------------------------------------------------------------
// Internals
// ------------------------------------------------------------------------------------------

fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_THRESHOLD, INSTANCE_BUMP);
}

fn read_admin(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&DataKey::Admin)
        .expect("admin is set by the constructor")
}

fn is_paused(env: &Env) -> bool {
    env.storage()
        .instance()
        .get(&DataKey::Paused)
        .unwrap_or(false)
}

fn read_config(env: &Env, asset_id: &Symbol) -> Result<AssetConfig, GuardError> {
    let key = DataKey::Asset(asset_id.clone());
    let config: AssetConfig = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(GuardError::UnknownAsset)?;
    env.storage()
        .persistent()
        .extend_ttl(&key, CONFIG_THRESHOLD, CONFIG_BUMP);
    // Reads keep the instance (admin, pause flag) alive too, not only admin writes.
    bump_instance(env);
    Ok(config)
}

fn validate_config(c: &AssetConfig) -> Result<(), GuardError> {
    let n = c.feeds.len();
    let ok = (1..=MAX_FEEDS).contains(&n)
        && (1..=n).contains(&c.min_sources)
        && (1..=10_000).contains(&c.max_deviation_bps)
        && (1..=MAX_AGE_LIMIT_SECS).contains(&c.max_age_secs)
        && c.decimals <= MAX_DECIMALS;
    if !ok {
        return Err(GuardError::InvalidConfig);
    }
    // The same oracle may not appear twice: otherwise one oracle could fake a quorum.
    for i in 0..n {
        for j in (i + 1)..n {
            if c.feeds.get_unchecked(i).oracle == c.feeds.get_unchecked(j).oracle {
                return Err(GuardError::InvalidConfig);
            }
        }
    }
    Ok(())
}

fn count_status(readings: &Vec<SourceReading>, s: SourceStatus) -> u32 {
    readings.iter().filter(|r| r.status == s).count() as u32
}

/// Scale `price` from `from` decimals to `to` decimals with checked math. `None` on overflow.
/// Scaling down truncates toward zero.
pub fn scale(price: i128, from: u32, to: u32) -> Option<i128> {
    if from == to {
        Some(price)
    } else if from > to {
        let f = 10i128.checked_pow(from - to)?;
        Some(price / f)
    } else {
        let f = 10i128.checked_pow(to - from)?;
        price.checked_mul(f)
    }
}

/// Median of a slice of positive prices. Even count → mean of the two middle values (rounded down).
/// Panics on an empty slice (callers ensure `min_sources >= 1`).
pub fn median(values: &mut [i128]) -> i128 {
    // insertion sort: n <= MAX_FEEDS
    for i in 1..values.len() {
        let mut j = i;
        while j > 0 && values[j - 1] > values[j] {
            values.swap(j - 1, j);
            j -= 1;
        }
    }
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        let (a, b) = (values[n / 2 - 1], values[n / 2]);
        // a/2 + b/2 + carry: no overflow for positive values
        a / 2 + b / 2 + (a % 2 + b % 2) / 2
    }
}

/// True if `p` is more than `max_bps` basis points away from `m` (m > 0). Exact (no rounding):
/// `|p - m| * 10000 > max_bps * m`. Overflow counts as "too far".
pub fn deviates(p: i128, m: i128, max_bps: u32) -> bool {
    let diff = (p - m).abs();
    match (diff.checked_mul(10_000), m.checked_mul(max_bps as i128)) {
        (Some(lhs), Some(rhs)) => lhs > rhs,
        _ => true,
    }
}

/// A raw answer from any oracle interface, before the common checks.
struct RawAnswer {
    /// `None` if the reported value does not fit in a positive-capable i128 (treated as Invalid).
    price: Option<i128>,
    decimals: u32,
    timestamp: u64,
}

/// Ask the feed's oracle in ITS interface. `None` = the call failed / no data (→ `Missing`).
/// Every call uses `try_`, so an oracle that returns an error, traps or returns the wrong type
/// can't break the guard.
fn fetch(env: &Env, feed: &Feed) -> Option<RawAnswer> {
    match &feed.source {
        Source::Sep40(asset) => {
            let client = Sep40Client::new(env, &feed.oracle);
            let data = match client.try_lastprice(asset) {
                Ok(Ok(Some(d))) => d,
                _ => return None,
            };
            let dec = match client.try_decimals() {
                Ok(Ok(d)) => d,
                _ => return None,
            };
            Some(RawAnswer {
                price: Some(data.price),
                decimals: dec,
                timestamp: data.timestamp,
            })
        }
        Source::Chainlink(data_id) => {
            let client = ChainlinkProxyClient::new(env, &feed.oracle);
            let round = match client.try_latest_round(data_id, &CHAINLINK_DECIMALS) {
                Ok(Ok(r)) => r,
                _ => return None,
            };
            Some(RawAnswer {
                price: round.answer.to_i128(),
                decimals: CHAINLINK_DECIMALS,
                timestamp: round.timestamp,
            })
        }
        Source::RedStone => {
            let client = RedStoneFeedClient::new(env, &feed.oracle);
            let (price, ts) = match client.try_read_price_and_timestamp() {
                Ok(Ok(v)) => v,
                _ => return None,
            };
            let dec = match client.try_decimals() {
                Ok(Ok(d)) if d <= u32::MAX as u64 => d as u32,
                _ => return None,
            };
            Some(RawAnswer {
                price: price.to_u128().and_then(|p| i128::try_from(p).ok()),
                decimals: dec,
                timestamp: ts,
            })
        }
    }
}

fn kind_of(source: &Source) -> u32 {
    match source {
        Source::Sep40(_) => KIND_SEP40,
        Source::Chainlink(_) => KIND_CHAINLINK,
        Source::RedStone => KIND_REDSTONE,
    }
}

/// Read one feed and run the per-source checks. A failing call (contract error, trap, wrong
/// return type, not a contract) becomes `Missing`. NOT caught (the whole invocation fails): an
/// oracle that exhausts the transaction budget, or whose instance/code has been archived. Use
/// `remove_feed` for those.
fn read_feed(env: &Env, feed: &Feed, config: &AssetConfig, now: u64) -> SourceReading {
    let mut r = SourceReading {
        oracle: feed.oracle.clone(),
        kind: kind_of(&feed.source),
        status: SourceStatus::Missing,
        raw_price: 0,
        price: 0,
        timestamp: 0,
    };
    let raw = match fetch(env, feed) {
        Some(a) if a.decimals <= 38 => a,
        _ => return r,
    };
    r.raw_price = raw.price.unwrap_or(0);
    r.timestamp = if feed.timestamp_ms {
        raw.timestamp / 1000
    } else {
        raw.timestamp
    };
    if r.timestamp > now.saturating_add(MAX_FUTURE_SKEW_SECS) {
        r.status = SourceStatus::FutureTimestamp;
        return r;
    }
    if now.saturating_sub(r.timestamp) > config.max_age_secs {
        r.status = SourceStatus::Stale;
        return r;
    }
    let price = match raw.price {
        Some(p) if p > 0 => p,
        _ => {
            r.status = SourceStatus::Invalid;
            return r;
        }
    };
    match scale(price, raw.decimals, config.decimals) {
        Some(p) if p > 0 => {
            r.price = p;
            r.status = SourceStatus::Used;
        }
        _ => r.status = SourceStatus::Invalid,
    }
    r
}

/// Core logic shared by `price`, `check` and `inspect`.
fn evaluate(
    env: &Env,
    config: &AssetConfig,
) -> (Vec<SourceReading>, Result<GuardedPrice, GuardError>) {
    let now = env.ledger().timestamp();
    let mut readings: Vec<SourceReading> = Vec::new(env);
    for feed in config.feeds.iter() {
        readings.push_back(read_feed(env, &feed, config, now));
    }

    // first median over all usable sources
    let mut buf = [0i128; MAX_FEEDS as usize];
    let mut n = 0usize;
    for r in readings.iter() {
        if r.status == SourceStatus::Used {
            buf[n] = r.price;
            n += 1;
        }
    }
    if (n as u32) < config.min_sources || n == 0 {
        return (readings, Err(GuardError::NotEnoughSources));
    }
    let m = median(&mut buf[..n]);

    // deviation pass
    let mut any_outlier = false;
    for i in 0..readings.len() {
        let mut r = readings.get_unchecked(i);
        if r.status == SourceStatus::Used && deviates(r.price, m, config.max_deviation_bps) {
            r.status = SourceStatus::Outlier;
            readings.set(i, r);
            any_outlier = true;
        }
    }
    if any_outlier && !config.drop_outliers {
        return (readings, Err(GuardError::Deviation));
    }

    // final median over the kept sources (single pass, documented in README)
    let mut n = 0usize;
    let mut oldest = u64::MAX;
    for r in readings.iter() {
        if r.status == SourceStatus::Used {
            buf[n] = r.price;
            n += 1;
            oldest = oldest.min(r.timestamp);
        }
    }
    if (n as u32) < config.min_sources || n == 0 {
        return (readings, Err(GuardError::NotEnoughSources));
    }
    let price = median(&mut buf[..n]);
    (
        readings,
        Ok(GuardedPrice {
            price,
            decimals: config.decimals,
            timestamp: oldest,
            sources_used: n as u32,
        }),
    )
}
