#![cfg(test)]
//! Mixed-interface tests: one asset read from a SEP-40 oracle (Reflector-style, 14 decimals,
//! seconds), a Chainlink Data Feeds proxy (I256 at 18 decimals, seconds) and a RedStone price feed
//! (U256 at 8 decimals, MILLISECONDS) — the three oracle "languages" on Stellar today.
#![allow(clippy::inconsistent_digit_grouping)]
extern crate std;

use super::*;
use mock_chainlink::{MockChainlink, MockChainlinkClient};
use mock_oracle::{Asset as MAsset, MockOracle, MockOracleClient};
use mock_redstone::{MockRedStone, MockRedStoneClient};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    Address, BytesN, Env, Symbol, I256, U256,
};

const NOW: u64 = 1_800_000_000;
const BTC_USD_ID: [u8; 32] = [
    0x01, 0xa0, 0xb4, 0xd9, 0x20, 0x00, 0x03, 0x32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
];

struct Multi {
    env: Env,
    guard: PriceGuardClient<'static>,
    sep40: MockOracleClient<'static>,
    chainlink: MockChainlinkClient<'static>,
    redstone: MockRedStoneClient<'static>,
    data_id: BytesN<32>,
    btc: Symbol,
}

/// Prices in whole USD cents (e.g. 86_400_00 = $86,400.00), all fresh at NOW.
fn multi(sep40_cents: i128, chainlink_cents: i128, redstone_cents: u128) -> Multi {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|l| l.timestamp = NOW);
    let admin = Address::generate(&env);
    let guard = PriceGuardClient::new(&env, &env.register(PriceGuard, (admin.clone(),)));

    let sep40 = MockOracleClient::new(&env, &env.register(MockOracle, (admin.clone(), 14u32)));
    let chainlink = MockChainlinkClient::new(&env, &env.register(MockChainlink, (admin.clone(),)));
    let redstone = MockRedStoneClient::new(&env, &env.register(MockRedStone, (admin.clone(),)));
    let data_id = BytesN::from_array(&env, &BTC_USD_ID);

    let m = Multi {
        btc: Symbol::new(&env, "BTC"),
        env,
        guard,
        sep40,
        chainlink,
        redstone,
        data_id,
    };
    m.set_sep40(sep40_cents, NOW);
    m.set_chainlink(chainlink_cents, NOW);
    m.set_redstone(redstone_cents, NOW * 1000);
    m
}

impl Multi {
    fn set_sep40(&self, cents: i128, ts: u64) {
        // 14 decimals
        self.sep40.set_price(
            &MAsset::Other(Symbol::new(&self.env, "BTC")),
            &(cents * 1_000_000_000_000),
            &ts,
        );
    }
    fn set_chainlink(&self, cents: i128, ts: u64) {
        // 18 decimals
        let v = I256::from_i128(&self.env, cents * 10_000_000_000_000_000);
        self.chainlink.set_round(&self.data_id, &v, &ts);
    }
    fn set_redstone(&self, cents: u128, ts_ms: u64) {
        // 8 decimals, ms
        self.redstone
            .set_value(&U256::from_u128(&self.env, cents * 1_000_000), &ts_ms);
    }
    fn feeds(&self) -> Vec<Feed> {
        let e = &self.env;
        soroban_sdk::vec![
            e,
            Feed {
                oracle: self.sep40.address.clone(),
                source: Source::Sep40(Asset::Other(Symbol::new(e, "BTC"))),
                timestamp_ms: false,
            },
            Feed {
                oracle: self.chainlink.address.clone(),
                source: Source::Chainlink(self.data_id.clone()),
                timestamp_ms: false,
            },
            Feed {
                oracle: self.redstone.address.clone(),
                source: Source::RedStone,
                timestamp_ms: true,
            },
        ]
    }
    fn configure(&self, min_sources: u32, drop_outliers: bool) {
        self.guard.set_asset(
            &self.btc,
            &AssetConfig {
                feeds: self.feeds(),
                max_age_secs: 600,
                max_deviation_bps: 100, // 1 %
                min_sources,
                drop_outliers,
                decimals: 7,
            },
        );
    }
    fn statuses(&self) -> std::vec::Vec<SourceStatus> {
        self.guard
            .inspect(&self.btc)
            .iter()
            .map(|r| r.status)
            .collect()
    }
}

/// $X.YY in 7 output decimals.
fn usd7(cents: i128) -> i128 {
    cents * 100_000
}

#[test]
fn three_interfaces_agree_gives_median() {
    let m = multi(86_400_00, 86_410_00, 86_390_00);
    m.configure(3, false);
    let p = m.guard.price(&m.btc);
    assert_eq!(p.price, usd7(86_400_00));
    assert_eq!(p.sources_used, 3);
    assert_eq!(p.decimals, 7);
    let r = m.guard.inspect(&m.btc);
    let kinds: std::vec::Vec<u32> = r.iter().map(|x| x.kind).collect();
    assert_eq!(kinds, [KIND_SEP40, KIND_CHAINLINK, KIND_REDSTONE]);
    // each reading is scaled to 7 decimals from 14 / 18 / 8
    let prices: std::vec::Vec<i128> = r.iter().map(|x| x.price).collect();
    assert_eq!(prices, [usd7(86_400_00), usd7(86_410_00), usd7(86_390_00)]);
    // RedStone's ms timestamp is converted to seconds
    assert_eq!(r.get(2).unwrap().timestamp, NOW);
}

#[test]
fn one_bad_oracle_is_rejected_in_strict_mode() {
    // Chainlink reports a crash to $50,000 that the other two don't see.
    let m = multi(86_400_00, 50_000_00, 86_390_00);
    m.configure(2, false);
    assert_eq!(m.guard.try_price(&m.btc), Err(Ok(GuardError::Deviation)));
    assert_eq!(
        m.statuses(),
        [
            SourceStatus::Used,
            SourceStatus::Outlier,
            SourceStatus::Used
        ]
    );
    match m.guard.check(&m.btc) {
        PriceCheck::Rejected(r) => {
            assert_eq!(r.reason, GuardError::Deviation as u32);
            assert_eq!((r.fresh_sources, r.outliers), (3, 1));
        }
        other => panic!("expected Rejected, got {:?}", other),
    }
}

#[test]
fn one_bad_oracle_is_dropped_in_drop_mode() {
    let m = multi(86_400_00, 86_420_00, 120_000_00);
    m.configure(2, true);
    let p = m.guard.price(&m.btc);
    assert_eq!(p.sources_used, 2);
    assert_eq!(p.price, usd7(86_410_00)); // mean of the two kept sources
    assert_eq!(m.statuses()[2], SourceStatus::Outlier);
}

#[test]
fn chainlink_outage_is_missing_and_others_still_work() {
    let m = multi(86_400_00, 86_400_00, 86_402_00);
    m.chainlink.set_broken(&true);
    m.configure(2, false);
    let p = m.guard.price(&m.btc);
    assert_eq!(p.sources_used, 2);
    assert_eq!(m.statuses()[1], SourceStatus::Missing);
    // ...but if we require all three, the price is refused.
    m.configure(3, false);
    assert_eq!(
        m.guard.try_price(&m.btc),
        Err(Ok(GuardError::NotEnoughSources))
    );
}

#[test]
fn redstone_outage_is_missing() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    m.redstone.set_broken(&true);
    m.configure(2, false);
    assert_eq!(m.guard.price(&m.btc).sources_used, 2);
    assert_eq!(m.statuses()[2], SourceStatus::Missing);
}

#[test]
fn chainlink_unknown_feed_id_is_missing() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    let mut feeds = m.feeds();
    let mut f = feeds.get(1).unwrap();
    f.source = Source::Chainlink(BytesN::from_array(&m.env, &[9u8; 32]));
    feeds.set(1, f);
    m.guard.set_asset(
        &m.btc,
        &AssetConfig {
            feeds,
            max_age_secs: 600,
            max_deviation_bps: 100,
            min_sources: 2,
            drop_outliers: false,
            decimals: 7,
        },
    );
    assert_eq!(m.statuses()[1], SourceStatus::Missing);
    assert_eq!(m.guard.price(&m.btc).sources_used, 2);
}

#[test]
fn stale_chainlink_and_stale_redstone_are_dropped() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    m.set_chainlink(86_400_00, NOW - 601);
    m.set_redstone(86_400_00, (NOW - 601) * 1000);
    m.configure(1, false);
    assert_eq!(
        m.statuses(),
        [SourceStatus::Used, SourceStatus::Stale, SourceStatus::Stale]
    );
    m.configure(2, false);
    assert_eq!(
        m.guard.try_price(&m.btc),
        Err(Ok(GuardError::NotEnoughSources))
    );
}

#[test]
fn redstone_with_wrong_unit_flag_fails_safe() {
    // Treating RedStone's ms timestamp as seconds puts it far in the future → refused, not used.
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    let mut feeds = m.feeds();
    let mut f = feeds.get(2).unwrap();
    f.timestamp_ms = false;
    feeds.set(2, f);
    m.guard.set_asset(
        &m.btc,
        &AssetConfig {
            feeds,
            max_age_secs: 600,
            max_deviation_bps: 100,
            min_sources: 1,
            drop_outliers: false,
            decimals: 7,
        },
    );
    assert_eq!(m.statuses()[2], SourceStatus::FutureTimestamp);
}

#[test]
fn chainlink_future_timestamp_is_refused() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    m.set_chainlink(86_400_00, NOW + MAX_FUTURE_SKEW_SECS + 1);
    m.configure(1, false);
    assert_eq!(m.statuses()[1], SourceStatus::FutureTimestamp);
}

#[test]
fn chainlink_negative_or_zero_answer_is_invalid() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    m.configure(1, false);
    m.chainlink
        .set_round(&m.data_id, &I256::from_i128(&m.env, -5), &NOW);
    assert_eq!(m.statuses()[1], SourceStatus::Invalid);
    m.chainlink
        .set_round(&m.data_id, &I256::from_i128(&m.env, 0), &NOW);
    assert_eq!(m.statuses()[1], SourceStatus::Invalid);
}

#[test]
fn chainlink_answer_too_big_for_i128_is_invalid() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    m.configure(1, false);
    // 2^127 * 4 does not fit in i128
    let huge = I256::from_i128(&m.env, i128::MAX).mul(&I256::from_i128(&m.env, 4));
    m.chainlink.set_round(&m.data_id, &huge, &NOW);
    let r = m.guard.inspect(&m.btc).get(1).unwrap();
    assert_eq!(r.status, SourceStatus::Invalid);
    assert_eq!(r.raw_price, 0);
}

#[test]
fn redstone_price_too_big_for_i128_is_invalid() {
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    m.configure(1, false);
    m.redstone
        .set_value(&U256::from_u128(&m.env, u128::MAX), &(NOW * 1000));
    assert_eq!(m.statuses()[2], SourceStatus::Invalid);
}

#[test]
fn wrong_interface_for_a_contract_is_missing_not_a_crash() {
    // Misconfiguration: a SEP-40 oracle registered as Chainlink, and Chainlink as RedStone.
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    let e = &m.env;
    m.guard.set_asset(
        &m.btc,
        &AssetConfig {
            feeds: soroban_sdk::vec![
                e,
                Feed {
                    oracle: m.sep40.address.clone(),
                    source: Source::Chainlink(m.data_id.clone()),
                    timestamp_ms: false,
                },
                Feed {
                    oracle: m.chainlink.address.clone(),
                    source: Source::RedStone,
                    timestamp_ms: false,
                },
                Feed {
                    oracle: m.redstone.address.clone(),
                    source: Source::RedStone,
                    timestamp_ms: true,
                },
            ],
            max_age_secs: 600,
            max_deviation_bps: 100,
            min_sources: 1,
            drop_outliers: false,
            decimals: 7,
        },
    );
    assert_eq!(
        m.statuses(),
        [
            SourceStatus::Missing,
            SourceStatus::Missing,
            SourceStatus::Used
        ]
    );
    assert_eq!(m.guard.price(&m.btc).sources_used, 1);
}

#[test]
fn same_chainlink_proxy_twice_is_rejected_config() {
    // One proxy serves many feeds; listing it twice for one asset would let it fake a quorum.
    let m = multi(86_400_00, 86_400_00, 86_400_00);
    let e = &m.env;
    let f = |id: [u8; 32]| Feed {
        oracle: m.chainlink.address.clone(),
        source: Source::Chainlink(BytesN::from_array(e, &id)),
        timestamp_ms: false,
    };
    let r = m.guard.try_set_asset(
        &m.btc,
        &AssetConfig {
            feeds: soroban_sdk::vec![e, f(BTC_USD_ID), f([2u8; 32])],
            max_age_secs: 600,
            max_deviation_bps: 100,
            min_sources: 2,
            drop_outliers: false,
            decimals: 7,
        },
    );
    assert_eq!(r, Err(Ok(GuardError::InvalidConfig)));
}
