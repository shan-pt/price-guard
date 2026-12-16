//! TEST / DEMO ONLY — a tiny look-alike of the Chainlink Data Feeds proxy on Stellar.
//!
//! Implements the read function Price Guard uses, `latest_round(data_id, decimals)`, with the same
//! `Round` field names and `ProxyReadError` codes as Chainlink's interface
//! (chainlink-stellar `contracts/common/interfaces/src/data_feeds_proxy.rs`), plus admin setters so
//! tests can make a feed go stale, jump, overflow or fail on purpose.
//! Answers are stored at 18 decimals, like Chainlink. Never use it as a real price source.
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, Address, BytesN, Env, I256,
};

/// Same field names as Chainlink's `Round` (answer: I256, round_id: u64, timestamp: u64 seconds).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Round {
    pub answer: I256,
    pub round_id: u64,
    pub timestamp: u64,
}

/// Same codes as Chainlink's `ProxyReadError`.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ProxyReadError {
    NoDataPresent = 50,
    InvalidDecimals = 51,
    RoundsToZero = 52,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Admin,
    Broken,
    Round(BytesN<32>),
}

const STORED_DECIMALS: u32 = 18;

#[contract]
pub struct MockChainlink;

#[contractimpl]
impl MockChainlink {
    pub fn __constructor(env: Env, admin: Address) {
        env.storage().instance().set(&Key::Admin, &admin);
    }

    /// Admin: set the latest round for a feed. `answer` is at 18 decimals.
    pub fn set_round(env: Env, data_id: BytesN<32>, answer: I256, timestamp: u64) {
        Self::admin(&env).require_auth();
        let prev: Option<Round> = env.storage().instance().get(&Key::Round(data_id.clone()));
        let round_id = prev.map(|r| r.round_id + 1).unwrap_or(1);
        env.storage().instance().set(
            &Key::Round(data_id),
            &Round {
                answer,
                round_id,
                timestamp,
            },
        );
    }

    /// Admin: simulate an outage (every read fails with `NoDataPresent`).
    pub fn set_broken(env: Env, broken: bool) {
        Self::admin(&env).require_auth();
        env.storage().instance().set(&Key::Broken, &broken);
    }

    pub fn latest_round(
        env: Env,
        data_id: BytesN<32>,
        decimals: u32,
    ) -> Result<Round, ProxyReadError> {
        if env.storage().instance().get(&Key::Broken).unwrap_or(false) {
            return Err(ProxyReadError::NoDataPresent);
        }
        if decimals > STORED_DECIMALS {
            return Err(ProxyReadError::InvalidDecimals);
        }
        let mut r: Round = env
            .storage()
            .instance()
            .get(&Key::Round(data_id))
            .ok_or(ProxyReadError::NoDataPresent)?;
        if decimals < STORED_DECIMALS {
            // Like Chainlink: lower precision truncates.
            let f = I256::from_i128(&env, 10i128.pow(STORED_DECIMALS - decimals));
            r.answer = r.answer.div(&f);
        }
        Ok(r)
    }

    pub fn decimals(_env: Env, _data_id: BytesN<32>) -> u32 {
        STORED_DECIMALS
    }
}

impl MockChainlink {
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
        let id = env.register(MockChainlink, (Address::generate(&env),));
        let c = MockChainlinkClient::new(&env, &id);
        let feed = BytesN::from_array(&env, &[1u8; 32]);
        assert_eq!(
            c.try_latest_round(&feed, &18),
            Err(Ok(ProxyReadError::NoDataPresent))
        );
        let v = I256::from_i128(&env, 86_400_000_000_000_000_000_000);
        c.set_round(&feed, &v, &1000);
        let r = c.latest_round(&feed, &18);
        assert_eq!((r.answer, r.round_id, r.timestamp), (v, 1, 1000));
        assert_eq!(
            c.latest_round(&feed, &8).answer,
            I256::from_i128(&env, 8_640_000_000_000)
        );
        c.set_broken(&true);
        assert_eq!(
            c.try_latest_round(&feed, &18),
            Err(Ok(ProxyReadError::NoDataPresent))
        );
    }

    #[test]
    #[should_panic]
    fn setter_needs_admin_auth() {
        let env = Env::default();
        let id = env.register(MockChainlink, (Address::generate(&env),));
        let c = MockChainlinkClient::new(&env, &id);
        c.set_round(
            &BytesN::from_array(&env, &[1u8; 32]),
            &I256::from_i128(&env, 1),
            &1,
        );
    }
}
