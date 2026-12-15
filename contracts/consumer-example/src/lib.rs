//! Example consumer: how a lending app would use Price Guard.
//!
//! `max_borrow` values collateral with the guarded price and refuses to answer when the guard
//! refuses. Integration is one cross-contract call; the client below only declares the types it
//! needs (same shapes as in price-guard, so values decode identically).
#![no_std]

use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, Env, Symbol};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardedPrice {
    pub price: i128,
    pub decimals: u32,
    pub timestamp: u64,
    pub sources_used: u32,
}

#[allow(dead_code)]
#[soroban_sdk::contractclient(name = "PriceGuardClient")]
pub trait PriceGuardApi {
    fn price(env: Env, asset_id: Symbol) -> GuardedPrice;
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ConsumerError {
    /// Price Guard refused the price (stale, not enough sources, deviation, paused, unknown asset).
    PriceRefused = 1,
    InvalidInput = 2,
    Overflow = 3,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Guard,
}

#[contract]
pub struct LendingExample;

#[contractimpl]
impl LendingExample {
    pub fn __constructor(env: Env, guard: Address) {
        env.storage().instance().set(&Key::Guard, &guard);
    }

    /// Max amount (in quote units, scaled by the guard's decimals) that may be borrowed against
    /// `collateral` units of `asset_id` at `ltv_bps` loan-to-value.
    pub fn max_borrow(
        env: Env,
        asset_id: Symbol,
        collateral: i128,
        ltv_bps: u32,
    ) -> Result<i128, ConsumerError> {
        if collateral < 0 || ltv_bps > 10_000 {
            return Err(ConsumerError::InvalidInput);
        }
        let guard: Address = env
            .storage()
            .instance()
            .get(&Key::Guard)
            .expect("constructor sets guard");
        let p = match PriceGuardClient::new(&env, &guard).try_price(&asset_id) {
            Ok(Ok(p)) => p,
            _ => return Err(ConsumerError::PriceRefused),
        };
        collateral
            .checked_mul(p.price)
            .and_then(|v| v.checked_mul(ltv_bps as i128))
            .map(|v| v / 10_000)
            .ok_or(ConsumerError::Overflow)
    }
}

#[cfg(test)]
mod test {
    extern crate std;
    use super::*;
    use mock_oracle::{Asset as MAsset, MockOracle, MockOracleClient};
    use price_guard::{Asset, AssetConfig, Feed, PriceGuard, PriceGuardClient as Guard};
    use soroban_sdk::{testutils::Address as _, testutils::Ledger as _, vec, Env};

    fn setup(price_b: i128) -> (Env, LendingExampleClient<'static>, Guard<'static>) {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().with_mut(|l| l.timestamp = 1_000_000);
        let admin = Address::generate(&env);
        let xlm = Symbol::new(&env, "XLM");
        let a = env.register(MockOracle, (admin.clone(), 7u32));
        let b = env.register(MockOracle, (admin.clone(), 7u32));
        MockOracleClient::new(&env, &a).set_price(
            &MAsset::Other(xlm.clone()),
            &2_000_000,
            &1_000_000,
        );
        MockOracleClient::new(&env, &b).set_price(
            &MAsset::Other(xlm.clone()),
            &price_b,
            &1_000_000,
        );
        let gid = env.register(PriceGuard, (admin.clone(),));
        let guard = Guard::new(&env, &gid);
        let feed = |o: Address| Feed {
            oracle: o,
            asset: Asset::Other(xlm.clone()),
            timestamp_ms: false,
        };
        guard.set_asset(
            &xlm,
            &AssetConfig {
                feeds: vec![&env, feed(a), feed(b)],
                max_age_secs: 300,
                max_deviation_bps: 100,
                min_sources: 2,
                drop_outliers: false,
                decimals: 7,
            },
        );
        let cid = env.register(LendingExample, (gid,));
        (env.clone(), LendingExampleClient::new(&env, &cid), guard)
    }

    #[test]
    fn borrows_against_safe_price() {
        let (env, c, _) = setup(2_000_000); // both feeds 0.2 USD
                                            // 1000 XLM * 0.2 * 50 % = 100 (scaled 1e7)
        assert_eq!(
            c.max_borrow(&Symbol::new(&env, "XLM"), &1000, &5000),
            100 * 10_000_000 // 100.0000000 quote units
        );
    }

    #[test]
    fn refuses_when_guard_refuses() {
        let (env, c, _) = setup(3_000_000); // feeds disagree by 50 %
        assert_eq!(
            c.try_max_borrow(&Symbol::new(&env, "XLM"), &1000, &5000),
            Err(Ok(ConsumerError::PriceRefused))
        );
    }

    #[test]
    fn refuses_when_paused() {
        let (env, c, guard) = setup(2_000_000);
        guard.set_paused(&true);
        assert_eq!(
            c.try_max_borrow(&Symbol::new(&env, "XLM"), &1000, &5000),
            Err(Ok(ConsumerError::PriceRefused))
        );
    }

    #[test]
    fn rejects_bad_input() {
        let (env, c, _) = setup(2_000_000);
        assert_eq!(
            c.try_max_borrow(&Symbol::new(&env, "XLM"), &-1, &5000),
            Err(Ok(ConsumerError::InvalidInput))
        );
        assert_eq!(
            c.try_max_borrow(&Symbol::new(&env, "XLM"), &1, &10_001),
            Err(Ok(ConsumerError::InvalidInput))
        );
    }
}
