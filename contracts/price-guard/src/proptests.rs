//! Property tests for the guard's invariants.
extern crate std;

use super::*;
use mock_oracle::{Asset as MAsset, MockOracle, MockOracleClient};
use proptest::prelude::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    Address, Env, Symbol,
};

const NOW: u64 = 1_800_000_000;

proptest! {
    #[test]
    fn median_is_between_min_and_max(mut v in prop::collection::vec(1i128..i128::MAX, 1..=8)) {
        let lo = *v.iter().min().unwrap();
        let hi = *v.iter().max().unwrap();
        let m = median(&mut v);
        prop_assert!(lo <= m && m <= hi);
    }

    #[test]
    fn scale_roundtrip_never_panics(p in any::<i128>(), from in 0u32..40, to in 0u32..40) {
        let _ = scale(p, from, to);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// For random feeds (price, age), a returned price:
    /// * uses at least `min_sources` sources,
    /// * is never older than `max_age_secs`,
    /// * lies within [min, max] of the fresh readings,
    /// * and every used source is within `max_deviation_bps` of the result's pre-filter median.
    #[test]
    fn guarded_price_invariants(
        feeds in prop::collection::vec((1i128..1_000_000_000, 0u64..1200), 1..=6),
        min_sources in 1u32..=6,
        max_dev in 1u32..=2000,
        drop_outliers in any::<bool>(),
    ) {
        let min_sources = min_sources.min(feeds.len() as u32);
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().with_mut(|l| l.timestamp = NOW);
        let admin = Address::generate(&env);
        let guard = PriceGuardClient::new(&env, &env.register(PriceGuard, (admin.clone(),)));
        let mut cfg_feeds = Vec::new(&env);
        for (price, age) in &feeds {
            let id = env.register(MockOracle, (admin.clone(), 7u32));
            MockOracleClient::new(&env, &id)
                .set_price(&MAsset::Other(Symbol::new(&env, "XLM")), price, &(NOW - age));
            cfg_feeds.push_back(Feed {
                oracle: id,
                source: Source::Sep40(Asset::Other(Symbol::new(&env, "XLM"))),
                timestamp_ms: false,
            });
        }
        let xlm = Symbol::new(&env, "XLM");
        let max_age = 600u64;
        guard.set_asset(&xlm, &AssetConfig {
            feeds: cfg_feeds,
            max_age_secs: max_age,
            max_deviation_bps: max_dev,
            min_sources,
            drop_outliers,
            decimals: 7,
        });

        let fresh: std::vec::Vec<i128> =
            feeds.iter().filter(|(_, a)| *a <= max_age).map(|(p, _)| *p).collect();

        match guard.try_price(&xlm) {
            Ok(Ok(p)) => {
                prop_assert!(p.sources_used >= min_sources);
                prop_assert!(NOW - p.timestamp <= max_age);
                prop_assert!(p.price >= *fresh.iter().min().unwrap());
                prop_assert!(p.price <= *fresh.iter().max().unwrap());
                if !drop_outliers {
                    // strict mode: every fresh source agreed with the median
                    let mut f = fresh.clone();
                    let m = median(&mut f);
                    prop_assert!(fresh.iter().all(|x| !deviates(*x, m, max_dev)));
                }
            }
            Ok(Err(_)) => prop_assert!(false, "conversion error"),
            Err(Ok(e)) => {
                prop_assert!(e == GuardError::NotEnoughSources || e == GuardError::Deviation);
                if e == GuardError::NotEnoughSources && !drop_outliers {
                    prop_assert!((fresh.len() as u32) < min_sources);
                }
            }
            Err(Err(_)) => prop_assert!(false, "guard trapped"),
        }
    }
}
