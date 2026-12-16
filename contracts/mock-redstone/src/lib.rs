//! TEST / DEMO ONLY — a tiny look-alike of a RedStone per-asset price feed on Stellar.
//!
//! Implements the read functions Price Guard uses, `read_price_and_timestamp() -> (U256, u64)`
//! and `decimals() -> u64`, like RedStone's `redstone-price-feed` contract
//! (redstone-oracles-monorepo `packages/stellar-connector`): 8 decimals, timestamp in
//! MILLISECONDS. Admin setters let tests make the feed stale, jump or fail on purpose.
//! Never use it as a real price source.
#![no_std]

use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, Env, U256};

#[contracttype]
#[derive(Clone)]
enum Key {
    Admin,
    Broken,
    Value,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum MockError {
    /// No value set yet, or `set_broken(true)` was called.
    NoData = 1,
}

#[contract]
pub struct MockRedStone;

#[contractimpl]
impl MockRedStone {
    pub fn __constructor(env: Env, admin: Address) {
        env.storage().instance().set(&Key::Admin, &admin);
    }

    /// Admin: set the price (8 decimals) and its timestamp in MILLISECONDS.
    pub fn set_value(env: Env, price: U256, timestamp_ms: u64) {
        Self::admin(&env).require_auth();
        env.storage()
            .instance()
            .set(&Key::Value, &(price, timestamp_ms));
    }

    /// Admin: simulate an outage.
    pub fn set_broken(env: Env, broken: bool) {
        Self::admin(&env).require_auth();
        env.storage().instance().set(&Key::Broken, &broken);
    }

    pub fn read_price_and_timestamp(env: Env) -> Result<(U256, u64), MockError> {
        if env.storage().instance().get(&Key::Broken).unwrap_or(false) {
            return Err(MockError::NoData);
        }
        env.storage()
            .instance()
            .get(&Key::Value)
            .ok_or(MockError::NoData)
    }

    pub fn decimals() -> u64 {
        8
    }
}

impl MockRedStone {
    fn admin(env: &Env) -> Address {
        env.storage()
            .instance()
            .get(&Key::Admin)
            .expect("constructor sets admin")
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    #[test]
    fn set_and_read() {
        let env = Env::default();
        env.mock_all_auths();
        let id = env.register(MockRedStone, (Address::generate(&env),));
        let c = MockRedStoneClient::new(&env, &id);
        assert_eq!(c.try_read_price_and_timestamp(), Err(Ok(MockError::NoData)));
        let p = U256::from_u128(&env, 8_640_000_000_000);
        c.set_value(&p, &1_000_000);
        assert_eq!(c.read_price_and_timestamp(), (p, 1_000_000));
        assert_eq!(c.decimals(), 8);
        c.set_broken(&true);
        assert_eq!(c.try_read_price_and_timestamp(), Err(Ok(MockError::NoData)));
    }
}
