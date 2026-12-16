#![cfg(test)]
// Prices are written with the underscore at the 7-decimal point: 1_000_0000 = 1.0000000
#![allow(clippy::inconsistent_digit_grouping)]
extern crate std;

use super::*;
use mock_oracle::{Asset as MAsset, MockOracle, MockOracleClient};
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _},
    vec, Address, Env, Symbol,
};

const NOW: u64 = 1_800_000_000;

struct Setup {
    env: Env,
    admin: Address,
    guard: PriceGuardClient<'static>,
    oracles: std::vec::Vec<MockOracleClient<'static>>,
    xlm: Symbol,
}

/// Guard + `n` mock oracles (7 decimals), all reporting `prices[i]` at NOW.
fn setup(prices: &[i128]) -> Setup {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.timestamp = NOW);
    let admin = Address::generate(&env);
    let guard_id = env.register(PriceGuard, (admin.clone(),));
    let guard = PriceGuardClient::new(&env, &guard_id);
    let mut oracles = std::vec::Vec::new();
    for p in prices {
        let id = env.register(MockOracle, (admin.clone(), 7u32));
        let c = MockOracleClient::new(&env, &id);
        c.set_price(&MAsset::Other(Symbol::new(&env, "XLM")), p, &NOW);
        oracles.push(c);
    }
    let xlm = Symbol::new(&env, "XLM");
    Setup {
        env,
        admin,
        guard,
        oracles,
        xlm,
    }
}

fn config(s: &Setup, min_sources: u32, drop_outliers: bool) -> AssetConfig {
    let mut feeds = Vec::new(&s.env);
    for o in &s.oracles {
        feeds.push_back(Feed {
            oracle: o.address.clone(),
            source: Source::Sep40(Asset::Other(Symbol::new(&s.env, "XLM"))),
            timestamp_ms: false,
        });
    }
    AssetConfig {
        feeds,
        max_age_secs: 600,
        max_deviation_bps: 200, // 2 %
        min_sources,
        drop_outliers,
        decimals: 7,
    }
}

fn masset(env: &Env) -> MAsset {
    MAsset::Other(Symbol::new(env, "XLM"))
}

// ---------------- pure helpers ----------------

#[test]
fn median_odd_even() {
    assert_eq!(median(&mut [3, 1, 2]), 2);
    assert_eq!(median(&mut [4, 1, 3, 2]), 2); // (2+3)/2 rounded down
    assert_eq!(median(&mut [10, 20]), 15);
    assert_eq!(median(&mut [7]), 7);
    assert_eq!(median(&mut [i128::MAX, i128::MAX]), i128::MAX); // no overflow
}

#[test]
fn scale_up_down_overflow() {
    assert_eq!(scale(1_2345678, 7, 7), Some(1_2345678));
    assert_eq!(scale(1_2345678, 7, 2), Some(123));
    assert_eq!(scale(123, 2, 7), Some(1_2300000));
    assert_eq!(scale(i128::MAX, 0, 18), None);
    assert_eq!(scale(5, 0, 39), None); // 10^39 overflows i128
}

#[test]
fn deviation_math() {
    assert!(!deviates(102, 100, 200)); // exactly 2 % is allowed
    assert!(deviates(103, 100, 200));
    assert!(deviates(97, 100, 200));
    assert!(deviates(i128::MAX, 1, 200)); // overflow counts as deviating
                                          // exact, no rounding: 2.0099 % must NOT pass a 2 % limit
    assert!(deviates(1_020_099, 1_000_000, 200));
    assert!(!deviates(1_020_000, 1_000_000, 200));
}

// ---------------- happy path ----------------

#[test]
fn median_of_three_agreeing_feeds() {
    let s = setup(&[1_000_0000, 1_010_0000, 1_005_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    let p = s.guard.price(&s.xlm);
    assert_eq!(
        p,
        GuardedPrice {
            price: 1_005_0000,
            decimals: 7,
            timestamp: NOW,
            sources_used: 3
        }
    );
}

#[test]
fn normalises_decimals_and_ms_timestamps() {
    let s = setup(&[1_000_0000, 1_000_0000]);
    // second oracle: 14 decimals, milliseconds
    s.oracles[1].set_decimals(&14);
    s.oracles[1].set_price(&masset(&s.env), &1_000_000_000_000_00, &(NOW * 1000));
    let mut c = config(&s, 2, false);
    let mut f = c.feeds.get(1).unwrap();
    f.timestamp_ms = true;
    c.feeds.set(1, f);
    s.guard.set_asset(&s.xlm, &c);
    assert_eq!(s.guard.price(&s.xlm).price, 1_000_0000);
    assert_eq!(s.guard.price(&s.xlm).sources_used, 2);
}

#[test]
fn returns_oldest_timestamp_of_used_sources() {
    let s = setup(&[1_000_0000, 1_000_0000]);
    s.oracles[0].set_price(&masset(&s.env), &1_000_0000, &(NOW - 100));
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    assert_eq!(s.guard.price(&s.xlm).timestamp, NOW - 100);
}

// ---------------- refusals ----------------

#[test]
fn stale_feed_dropped_then_not_enough_sources() {
    let s = setup(&[1_000_0000, 1_000_0000, 1_000_0000]);
    s.oracles[0].set_price(&masset(&s.env), &1_000_0000, &(NOW - 601));
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    assert_eq!(s.guard.price(&s.xlm).sources_used, 2); // still fine with 2

    s.oracles[1].set_price(&masset(&s.env), &1_000_0000, &(NOW - 10_000));
    assert_eq!(
        s.guard.try_price(&s.xlm),
        Err(Ok(GuardError::NotEnoughSources))
    );
    let r = s.guard.inspect(&s.xlm);
    assert_eq!(r.get(0).unwrap().status, SourceStatus::Stale);
    assert_eq!(r.get(1).unwrap().status, SourceStatus::Stale);
    assert_eq!(r.get(2).unwrap().status, SourceStatus::Used);
}

#[test]
fn future_timestamp_dropped() {
    let s = setup(&[1_000_0000, 1_000_0000]);
    s.oracles[0].set_price(&masset(&s.env), &1_000_0000, &(NOW + 3600));
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    assert_eq!(s.guard.price(&s.xlm).sources_used, 1);
    assert_eq!(
        s.guard.inspect(&s.xlm).get(0).unwrap().status,
        SourceStatus::FutureTimestamp
    );
}

#[test]
fn small_clock_skew_allowed() {
    let s = setup(&[1_000_0000]);
    s.oracles[0].set_price(&masset(&s.env), &1_000_0000, &(NOW + MAX_FUTURE_SKEW_SECS));
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    assert_eq!(s.guard.price(&s.xlm).sources_used, 1);
}

#[test]
fn zero_or_negative_price_is_invalid() {
    let s = setup(&[0, -5, 1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    assert_eq!(s.guard.price(&s.xlm).sources_used, 1);
    let r = s.guard.inspect(&s.xlm);
    assert_eq!(r.get(0).unwrap().status, SourceStatus::Invalid);
    assert_eq!(r.get(1).unwrap().status, SourceStatus::Invalid);
}

#[test]
fn broken_oracle_is_missing_not_fatal() {
    let s = setup(&[1_000_0000, 1_000_0000, 1_000_0000]);
    s.oracles[2].set_broken(&true);
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    assert_eq!(s.guard.price(&s.xlm).sources_used, 2);
    assert_eq!(
        s.guard.inspect(&s.xlm).get(2).unwrap().status,
        SourceStatus::Missing
    );
}

#[test]
fn oracle_without_price_for_asset_is_missing() {
    let s = setup(&[1_000_0000, 1_000_0000]);
    let mut c = config(&s, 1, false);
    let mut f = c.feeds.get(0).unwrap();
    f.source = Source::Sep40(Asset::Other(Symbol::new(&s.env, "BTC")));
    c.feeds.set(0, f);
    s.guard.set_asset(&s.xlm, &c);
    assert_eq!(
        s.guard.inspect(&s.xlm).get(0).unwrap().status,
        SourceStatus::Missing
    );
    assert_eq!(s.guard.price(&s.xlm).sources_used, 1);
}

#[test]
fn non_contract_address_is_missing() {
    let s = setup(&[1_000_0000]);
    let mut c = config(&s, 1, false);
    c.feeds.push_back(Feed {
        oracle: Address::generate(&s.env), // not a deployed contract
        source: Source::Sep40(Asset::Other(Symbol::new(&s.env, "XLM"))),
        timestamp_ms: false,
    });
    s.guard.set_asset(&s.xlm, &c);
    assert_eq!(s.guard.price(&s.xlm).sources_used, 1);
    assert_eq!(
        s.guard.inspect(&s.xlm).get(1).unwrap().status,
        SourceStatus::Missing
    );
}

#[test]
fn deviation_rejects_in_strict_mode() {
    let s = setup(&[1_000_0000, 1_001_0000, 1_500_0000]); // third is +50 %
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    assert_eq!(s.guard.try_price(&s.xlm), Err(Ok(GuardError::Deviation)));
    assert_eq!(
        s.guard.inspect(&s.xlm).get(2).unwrap().status,
        SourceStatus::Outlier
    );
}

#[test]
fn deviation_drops_outlier_in_drop_mode() {
    let s = setup(&[1_000_0000, 1_001_0000, 1_500_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 2, true));
    let p = s.guard.price(&s.xlm);
    assert_eq!(p.sources_used, 2);
    assert_eq!(p.price, 1_000_5000);
}

#[test]
fn drop_mode_still_needs_min_sources() {
    // two feeds that disagree by 50 %: each is an outlier vs. the median → nothing left
    let s = setup(&[1_000_0000, 1_500_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 1, true));
    assert_eq!(
        s.guard.try_price(&s.xlm),
        Err(Ok(GuardError::NotEnoughSources))
    );
}

#[test]
fn unknown_asset() {
    let s = setup(&[1]);
    let btc = Symbol::new(&s.env, "BTC");
    assert_eq!(s.guard.try_price(&btc), Err(Ok(GuardError::UnknownAsset)));
    assert_eq!(s.guard.try_check(&btc), Err(Ok(GuardError::UnknownAsset)));
}

// ---------------- check() + events ----------------

#[test]
fn check_returns_rejected_and_emits_event() {
    let s = setup(&[1_000_0000, 1_500_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    let r = s.guard.check(&s.xlm);
    assert_eq!(
        r,
        PriceCheck::Rejected(Rejection {
            reason: GuardError::Deviation as u32,
            fresh_sources: 2,
            outliers: 2
        })
    );
    let events = s.env.events().all();
    let last = events.events().last().unwrap().clone();
    // topics: "guard", "rejected", asset
    let body = std::format!("{:?}", last);
    assert!(body.contains("rejected"), "{body}");
}

#[test]
fn check_returns_safe() {
    let s = setup(&[1_000_0000, 1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    match s.guard.check(&s.xlm) {
        PriceCheck::Safe(p) => assert_eq!(p.price, 1_000_0000),
        other => panic!("expected Safe, got {other:?}"),
    }
}

// ---------------- pause ----------------

#[test]
fn pause_refuses_everything() {
    let s = setup(&[1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    s.guard.set_paused(&true);
    assert!(s.guard.is_paused());
    assert_eq!(s.guard.try_price(&s.xlm), Err(Ok(GuardError::Paused)));
    assert_eq!(
        s.guard.check(&s.xlm),
        PriceCheck::Rejected(Rejection {
            reason: GuardError::Paused as u32,
            fresh_sources: 0,
            outliers: 0
        })
    );
    s.guard.set_paused(&false);
    assert_eq!(s.guard.price(&s.xlm).price, 1_000_0000);
}

// ---------------- config validation ----------------

#[test]
fn rejects_invalid_configs() {
    let s = setup(&[1, 1, 1]);
    let good = config(&s, 2, false);

    let mut c = good.clone();
    c.min_sources = 0;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    let mut c = good.clone();
    c.min_sources = 4;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    let mut c = good.clone();
    c.max_deviation_bps = 10_001;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    let mut c = good.clone();
    c.max_deviation_bps = 0;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    let mut c = good.clone();
    c.max_age_secs = 0;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    let mut c = good.clone();
    c.decimals = 19;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    let mut c = good.clone();
    c.feeds = Vec::new(&s.env);
    c.min_sources = 1;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    // duplicate oracle → could fake a quorum
    let mut c = good.clone();
    c.feeds.set(1, c.feeds.get(0).unwrap());
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    // too many feeds
    let mut c = good.clone();
    for _ in 0..MAX_FEEDS {
        c.feeds.push_back(Feed {
            oracle: Address::generate(&s.env),
            source: Source::Sep40(Asset::Other(Symbol::new(&s.env, "XLM"))),
            timestamp_ms: false,
        });
    }
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );

    assert_eq!(s.guard.try_set_asset(&s.xlm, &good), Ok(Ok(())));
    assert_eq!(s.guard.get_asset(&s.xlm), good);
}

#[test]
fn remove_asset() {
    let s = setup(&[1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    s.guard.remove_asset(&s.xlm);
    assert_eq!(s.guard.try_price(&s.xlm), Err(Ok(GuardError::UnknownAsset)));
    assert_eq!(
        s.guard.try_remove_asset(&s.xlm),
        Err(Ok(GuardError::UnknownAsset))
    );
}

// ---------------- access control ----------------

#[test]
fn admin_fns_require_admin_auth() {
    let s = setup(&[1_000_0000]);
    let c = config(&s, 1, false);
    s.guard.set_asset(&s.xlm, &c);
    // the last call must have been authorised by the admin, and only the admin
    let auths = s.env.auths();
    assert_eq!(auths.len(), 1);
    assert_eq!(auths[0].0, s.admin);
}

#[test]
#[should_panic]
fn set_asset_without_auth_fails() {
    let env = Env::default(); // no mock_all_auths
    let admin = Address::generate(&env);
    let id = env.register(PriceGuard, (admin,));
    let g = PriceGuardClient::new(&env, &id);
    let o = Address::generate(&env);
    g.set_asset(
        &Symbol::new(&env, "XLM"),
        &AssetConfig {
            feeds: vec![
                &env,
                Feed {
                    oracle: o,
                    source: Source::Sep40(Asset::Other(Symbol::new(&env, "XLM"))),
                    timestamp_ms: false,
                },
            ],
            max_age_secs: 60,
            max_deviation_bps: 100,
            min_sources: 1,
            drop_outliers: false,
            decimals: 7,
        },
    );
}

#[test]
#[should_panic]
fn set_paused_without_auth_fails() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let id = env.register(PriceGuard, (admin,));
    PriceGuardClient::new(&env, &id).set_paused(&true);
}

#[test]
fn two_step_admin_transfer() {
    let s = setup(&[1]);
    let new_admin = Address::generate(&s.env);
    assert_eq!(
        s.guard.try_accept_admin(),
        Err(Ok(GuardError::NoPendingAdmin))
    );
    s.guard.propose_admin(&new_admin);
    assert_eq!(s.guard.admin(), s.admin); // not changed yet
    s.guard.accept_admin();
    assert_eq!(s.env.auths()[0].0, new_admin); // the NEW admin signed the accept
    assert_eq!(s.guard.admin(), new_admin);
    assert_eq!(
        s.guard.try_accept_admin(),
        Err(Ok(GuardError::NoPendingAdmin))
    );
}

// ---------------- added after independent review (2026-12-15) ----------------

#[test]
fn rejection_counts_fresh_and_outliers_in_drop_mode() {
    // 3 feeds, min 3, drop mode, one outlier → NotEnoughSources with 3 fresh, 1 outlier
    let s = setup(&[1_000_0000, 1_001_0000, 1_500_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 3, true));
    assert_eq!(
        s.guard.check(&s.xlm),
        PriceCheck::Rejected(Rejection {
            reason: GuardError::NotEnoughSources as u32,
            fresh_sources: 3,
            outliers: 1
        })
    );
}

#[test]
fn max_age_is_capped() {
    let s = setup(&[1, 1]);
    let mut c = config(&s, 1, false);
    c.max_age_secs = MAX_AGE_LIMIT_SECS + 1;
    assert_eq!(
        s.guard.try_set_asset(&s.xlm, &c),
        Err(Ok(GuardError::InvalidConfig))
    );
    c.max_age_secs = MAX_AGE_LIMIT_SECS;
    assert_eq!(s.guard.try_set_asset(&s.xlm, &c), Ok(Ok(())));
}

#[test]
fn unknown_asset_wins_over_pause_in_both_paths() {
    let s = setup(&[1]);
    s.guard.set_paused(&true);
    let btc = Symbol::new(&s.env, "BTC");
    assert_eq!(s.guard.try_price(&btc), Err(Ok(GuardError::UnknownAsset)));
    assert_eq!(s.guard.try_check(&btc), Err(Ok(GuardError::UnknownAsset)));
}

#[test]
fn remove_feed_for_incident_response() {
    let s = setup(&[1_000_0000, 1_000_0000, 1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 2, false));
    s.guard.remove_feed(&s.xlm, &s.oracles[2].address);
    let c = s.guard.get_asset(&s.xlm);
    assert_eq!(c.feeds.len(), 2);
    assert!(c.feeds.iter().all(|f| f.oracle != s.oracles[2].address));
    assert_eq!(s.guard.price(&s.xlm).sources_used, 2);
    // unknown oracle
    assert_eq!(
        s.guard.try_remove_feed(&s.xlm, &Address::generate(&s.env)),
        Err(Ok(GuardError::InvalidConfig))
    );
    // would leave fewer feeds than min_sources
    assert_eq!(
        s.guard.try_remove_feed(&s.xlm, &s.oracles[1].address),
        Err(Ok(GuardError::InvalidConfig))
    );
}

#[test]
#[should_panic]
fn remove_feed_without_auth_fails() {
    let s = setup(&[1_000_0000, 1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    s.env.set_auths(&[]);
    s.guard.remove_feed(&s.xlm, &s.oracles[1].address);
}

#[test]
fn reads_extend_instance_ttl() {
    use soroban_sdk::testutils::storage::Instance as _;
    let s = setup(&[1_000_0000]);
    s.guard.set_asset(&s.xlm, &config(&s, 1, false));
    // advance ~20 days: below the bump threshold, so the next read must extend the TTL
    s.env.ledger().with_mut(|l| {
        l.sequence_number += 20 * 17_280;
        l.timestamp += 20 * 86_400;
    });
    s.oracles[0].set_price(&masset(&s.env), &1_000_0000, &(NOW + 20 * 86_400));
    let before = s
        .env
        .as_contract(&s.guard.address, || s.env.storage().instance().get_ttl());
    s.guard.price(&s.xlm);
    let after = s
        .env
        .as_contract(&s.guard.address, || s.env.storage().instance().get_ttl());
    assert!(after > before, "before {before}, after {after}");
}
