# Why Price Guard?

**In one sentence:** Price Guard is a shared Soroban contract that reads the **same price from
three different oracle interfaces** (Reflector/SEP-40, Chainlink, RedStone), demands a **quorum of N
fresh, agreeing sources**, and returns **one checked price or a typed, public reason why not**.

Every claim below links to the code or the test that proves it. Statements about other projects come
only from their public docs, read on 2026-12-16 (links in the table). If a doc doesn't say something,
we write "not stated", and we don't guess.

---

## 1. The problem, with one example

A lending app on Stellar needs "1 BTC = ? USD" to decide how much a user can borrow, and when to
liquidate.

- If it trusts **one** oracle and that oracle is stale, wrong or manipulated, the app lends too much or
  liquidates users unfairly. Real losses from bad prices have reached about $100M in single incidents
  on other chains (for example Mango Markets in 2022).
- Stellar now has **six** oracle providers (Reflector, RedStone, Band, DIA, Pyth, Chainlink), and they
  **don't share one interface**. Reflector speaks SEP-40 (`lastprice`). Chainlink uses
  `latest_round(data_id, decimals)` with an `I256` answer. RedStone's per-asset feeds use
  `read_price_and_timestamp()` with a `U256` price and **millisecond** timestamps.
- So each app either trusts one feed, or writes and audits its own glue code for every interface.

## 2. What already exists (honest comparison)

| | `safe-oracle` | Alula aggregated oracle | **Price Guard** |
|---|---|---|---|
| What it is | Rust **library** compiled into each app | Oracle option chosen by a market admin **inside Alula** | **Deployed shared contract**; any app calls `price("BTC")` |
| Oracles read | Wraps Reflector calls, plus an optional secondary oracle for a cross-check | SEP-40 only. Chainlink, RedStone and Soroswap go through Alula's own SEP-40 **adapter contracts** | SEP-40, Chainlink and RedStone read **natively in one contract**, with no adapter contracts |
| Combines many sources by median | Not stated (primary + secondary cross-check) | Yes, across SEP-40 sources | Yes, up to 8 sources |
| **Minimum number of sources (quorum)** | n/a | Not stated. Unusable sources are dropped, and if none is usable, no price | **Yes:** `min_sources`, so "2 of 3 must be fresh and agree" |
| Staleness / future timestamps | Staleness: yes | Staleness: yes | Both, per source |
| Deviation handling | Deviation vs previous price + cross-source | Circuit breaker vs previous accepted median | vs the **current median**: strict (refuse) or drop the outlier |
| Liquidity / thin-market checks | **Yes** (SDEX volume, unique traders) | Not stated | No |
| Auto-halt circuit breaker | **Yes** | **Yes** | No (manual `set_paused`) |
| Why a price was refused | Typed errors | Event when the breaker trips; stale sources "silently dropped" | **Typed error for every case + `rejected` event + per-source `inspect`** |
| Dashboard | Project site | Not stated | **Yes:** read-only, no wallet |
| Tests | 310 (badge), adversarial review | Not stated | 59 (unit, property-based, integration) |

Sources: [safe-oracle on docs.rs](https://docs.rs/crate/safe-oracle/0.4.0) ·
[Alula oracle docs](https://alula-docs.pages.dev/tech-docs/risk-management/oracle) ·
[Stellar oracle providers](https://developers.stellar.org/docs/data/oracles/oracle-providers) ·
[Chainlink on Stellar](https://docs.chain.link/data-feeds/stellar)

**Our view:** `safe-oracle` is the deepest single-feed protection. Alula's aggregator is a strong
built-in choice for Alula markets. Price Guard is the **shared, multi-interface, quorum-based** option for
everyone else, and the three can be combined.

## 3. What Price Guard adds, with proof

| # | Difference | Why it matters | Proof |
|---|---|---|---|
| 1 | **Three oracle interfaces natively in one contract** (`Source::Sep40 / Chainlink / RedStone`) | No extra adapter contracts to deploy, trust, keep alive and audit. Each one-hop adapter is another failure point | `contracts/price-guard/src/lib.rs` → `fetch()`; test `three_interfaces_agree_gives_median`; **live on testnet** (README "Testnet deployment") |
| 2 | **Quorum: N of M sources must be fresh** | With 1 of 3 sources alive, "median of what's left" means trusting a single oracle again. Price Guard refuses (`NotEnoughSources`) | `chainlink_outage_is_missing_and_others_still_work`, `stale_chainlink_and_stale_redstone_are_dropped` |
| 3 | **Unit and type safety across providers**: 14 / 18 / 8 decimals, seconds vs ms, `i128` / `I256` / `U256` | The classic integration bug is a wrong unit. A wrong setting **fails safe** (the source is refused, not trusted) | `redstone_with_wrong_unit_flag_fails_safe`, `chainlink_answer_too_big_for_i128_is_invalid`, `redstone_price_too_big_for_i128_is_invalid` |
| 4 | **A broken or misconfigured oracle can't break the guard** | Every call is `try_`, so errors, wrong interfaces and unknown feed IDs become `Missing` | `wrong_interface_for_a_contract_is_missing_not_a_crash`, `chainlink_unknown_feed_id_is_missing` |
| 5 | **Public "why refused" log** | `check()` returns `Rejected{reason, fresh_sources, outliers}` and emits a `rejected` event for every reason, not only deviation. `inspect()` shows each source and its interface | `check` / `inspect` in `lib.rs`; dashboard `web/` |
| 6 | **One quorum can't be faked by one provider** | One Chainlink proxy serves many feeds. Listing it twice for an asset is refused | `same_chainlink_proxy_twice_is_rejected_config` |

## 4. Scenarios (BTC, three sources: Reflector, Chainlink, RedStone)

| Situation | Price Guard result (config: `min_sources = 2`, 1 % max deviation) |
|---|---|
| All three agree ($86,400 / $86,410 / $86,390) | ✅ `$86,400` (median), `sources_used = 3` |
| Chainlink reports a crash to $50,000 | Strict: ❌ `Deviation`, logged. Drop mode: ✅ median of the other two |
| Chainlink is down | ✅ from the 2 remaining sources; ❌ `NotEnoughSources` if you require 3 |
| Two of three are stale | ❌ `NotEnoughSources`: it **won't** fall back to a single oracle |
| RedStone configured with the wrong time unit | That source is refused (`FutureTimestamp`), and the others still work |

Each row is a test in `contracts/price-guard/src/test_multi.rs`.

## 5. What we do NOT do (so you don't have to find it)

- No liquidity or thin-market checks (`safe-oracle` has them). No automatic circuit breaker against the
  previous price (Alula and `safe-oracle` have one). We have a manual pause and `remove_feed`.
- Pyth, Band and DIA interfaces are not supported yet. The `Source` enum is built to add them.
- Testnet only, not audited. Admin is a single key (use a multisig in production).
- Testnet prices aren't market prices. The live deployment (README "Testnet deployment") shows real
  testnet readings with their timestamps, and the Chainlink testnet feed updated about once an hour.
  **We don't fake on-chain results.**

## 6. Verify it in 2 minutes

```bash
cargo test                 # 59 tests, no network needed
# live, read-only (any testnet account as --source-account):
stellar contract invoke --network testnet --send=no --id CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT -- inspect --asset_id BTC_LIVE
stellar contract build     # builds the wasm (stellar-cli 30.0.1)
grep -n "fn fetch" -A50 contracts/price-guard/src/lib.rs   # the three interfaces
```

---

<details>
<summary>Machine-readable summary</summary>

```yaml
project: Price Guard
chain: Stellar (Soroban), testnet
category: oracle safety / DeFi infrastructure
one_liner: Shared contract giving one quorum-checked price from SEP-40, Chainlink and RedStone oracles, or a typed public refusal.
oracle_interfaces_supported: [SEP-40 (Reflector), Chainlink Data Feeds proxy (latest_round, I256), RedStone price feed (read_price_and_timestamp, U256, ms)]
key_features:
  - native multi-interface reads in one contract (no adapter contracts)
  - quorum min_sources (N of M) with median
  - per-source staleness, future-timestamp, invalid-value checks
  - strict or drop-outlier deviation modes vs current median
  - typed errors + on-chain rejected events + per-source inspect()
  - read-only dashboard
tests: 59 passing (cargo test)
testnet_deployment: price-guard CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT (BTC_LIVE = real Reflector + Chainlink + RedStone)
prior_art_acknowledged: [safe-oracle (crates.io), Alula aggregated oracle]
not_included: [liquidity checks, automatic circuit breaker, Pyth/Band/DIA interfaces, audit]
evidence:
  code: contracts/price-guard/src/lib.rs
  multi_interface_tests: contracts/price-guard/src/test_multi.rs
  security: SECURITY.md
```
</details>
