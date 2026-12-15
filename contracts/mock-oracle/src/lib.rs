//! TEST / DEMO ONLY — a tiny SEP-40-style price oracle.
//!
//! It implements the read functions Price Guard uses (`lastprice`, `decimals`, `resolution`)
//! with the same `Asset` / `PriceData` types as Reflector (SEP-40), plus admin setters so tests
//! and the testnet demo can make a feed go stale, jump, or fail on purpose.
//! Never use it as a real price source.
#![no_std]

use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, Env, Symbol};

/// SEP-40 asset identifier (same shape as Reflector's).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

/// SEP-40 price record. `timestamp` is in seconds (Reflector) unless the feed is configured as ms.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Admin,
    Decimals,
    Broken,
    Price(Asset),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum MockError {
    /// `set_broken(true)` was called: every read fails, to simulate an oracle outage.
    Broken = 1,
}

#[contract]
pub struct MockOracle;

#[contractimpl]
impl MockOracle {
    pub fn __constructor(env: Env, admin: Address, decimals: u32) {
        env.storage().instance().set(&Key::Admin, &admin);
        env.storage().instance().set(&Key::Decimals, &decimals);
    }

    /// Admin: set the latest price for an asset.
    pub fn set_price(env: Env, asset: Asset, price: i128, timestamp: u64) {
        Self::admin(&env).require_auth();
        env.storage()
            .instance()
            .set(&Key::Price(asset), &PriceData { price, timestamp });
    }

    /// Admin: change the decimals this feed reports.
    pub fn set_decimals(env: Env, decimals: u32) {
        Self::admin(&env).require_auth();
        env.storage().instance().set(&Key::Decimals, &decimals);
    }

    /// Admin: simulate an outage (all reads fail with `MockError::Broken`).
    pub fn set_broken(env: Env, broken: bool) {
        Self::admin(&env).require_auth();
        env.storage().instance().set(&Key::Broken, &broken);
    }

    // ---- SEP-40 read interface ----

    pub fn lastprice(env: Env, asset: Asset) -> Result<Option<PriceData>, MockError> {
        Self::ensure_ok(&env)?;
        Ok(env.storage().instance().get(&Key::Price(asset)))
    }

    pub fn decimals(env: Env) -> Result<u32, MockError> {
        Self::ensure_ok(&env)?;
        Ok(env.storage().instance().get(&Key::Decimals).unwrap_or(14))
    }

    pub fn resolution(env: Env) -> Result<u32, MockError> {
        Self::ensure_ok(&env)?;
        Ok(300)
    }
}

impl MockOracle {
    fn admin(env: &Env) -> Address {
        env.storage()
            .instance()
            .get(&Key::Admin)
            .expect("constructor sets admin")
    }

    fn ensure_ok(env: &Env) -> Result<(), MockError> {
        if env.storage().instance().get(&Key::Broken).unwrap_or(false) {
            Err(MockError::Broken)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{testutils::Address as _, Symbol};

    #[test]
    fn set_and_read() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let id = env.register(MockOracle, (admin, 7u32));
        let c = MockOracleClient::new(&env, &id);
        let a = Asset::Other(Symbol::new(&env, "XLM"));
        assert_eq!(c.lastprice(&a), None);
        c.set_price(&a, &123, &1000);
        assert_eq!(
            c.lastprice(&a),
            Some(PriceData {
                price: 123,
                timestamp: 1000
            })
        );
        assert_eq!(c.decimals(), 7);
        c.set_broken(&true);
        assert_eq!(c.try_lastprice(&a), Err(Ok(MockError::Broken)));
    }

    #[test]
    #[should_panic]
    fn setter_needs_admin_auth() {
        let env = Env::default();
        let admin = Address::generate(&env);
        let id = env.register(MockOracle, (admin, 7u32));
        let c = MockOracleClient::new(&env, &id);
        c.set_price(&Asset::Other(Symbol::new(&env, "XLM")), &1, &1);
    }
}
