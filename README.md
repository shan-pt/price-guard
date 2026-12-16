# Price Guard

**One Soroban contract that turns several oracle feeds (Reflector/SEP-40, Chainlink and RedStone, each in its
own interface) into one quorum-checked price you can act on, or a clear, public refusal.**

> **How it compares:** [WHY.md](WHY.md) has a 2-minute comparison with existing projects (`safe-oracle`, Alula),
> with a proof (test name) for every claim.

Stellar testnet only.

## Problem

Any Soroban app that moves money based on a price (lending, liquidations, stablecoin minting, perps) needs a price
it can trust. Stellar now has six oracle providers, but they speak **different interfaces**: SEP-40 `lastprice`;
Chainlink `latest_round` with an `I256` answer; RedStone `read_price_and_timestamp` with a `U256` price and
millisecond timestamps. So each app wires up one feed by hand and writes its own staleness checks (or forgets to).
A single stale or manipulated feed is enough to drain a lending pool.

## Solution

Price Guard is a **shared, deployed guard contract**. An admin sets each asset up once. Then any number of
consumer contracts call `price("BTC")` and get either a checked price or an error.

For each asset it:

1. reads up to 8 feeds, each in its own interface (`Source` enum):
   - `Sep40(asset)`: `lastprice` / `decimals` (Reflector, any SEP-40 oracle),
   - `Chainlink(data_id)`: Chainlink Data Feeds proxy `latest_round(data_id, 18)`, `I256` answer (checked conversion),
   - `RedStone`: RedStone per-asset feed `read_price_and_timestamp()`, `U256` price (checked conversion), ms timestamps,
2. converts every answer to one decimal scale and to seconds (per-feed `timestamp_ms` flag),
3. drops readings that are **missing / failing**, **stale** (older than `max_age_secs`), **from the future**
   (more than 60 s ahead), or **non-positive**,
4. needs at least `min_sources` usable readings,
5. takes the **median**, then either **rejects** (strict mode) or **drops** (drop mode) any source more than
   `max_deviation_bps` away from it,
6. returns `{price, decimals, timestamp (oldest used), sources_used}`.

Three read paths:

| Function | For | Behaviour |
|---|---|---|
| `price(asset)` | consumer contracts | returns the checked price, or fails with `GuardError` |
| `check(asset)` | dashboards, keepers | never fails for a known asset: returns `Safe(..)` or `Rejected{reason, fresh_sources, outliers}` and emits an event. If you send it as a transaction, the `rejected` event stays on-chain as a **public record of refused prices** (events from a failing call are thrown away, so `price()` can't do this) |
| `inspect(asset)` | debugging, UI | every raw reading, its interface (`kind`: 0 SEP-40, 1 Chainlink, 2 RedStone) and why it was used or dropped |

Admin: two-step transfer (`propose_admin` / `accept_admin`), `set_paused`, `set_asset` (checked config),
`remove_asset`, and `remove_feed` for incident response.

### Prior art, and how this differs

Short version. The full table, with sources and a proof for each claim, is in [WHY.md](WHY.md).

- [`safe-oracle`](https://crates.io/crates/safe-oracle) (Apache-2.0) is a Rust **library** compiled into each app.
  It wraps **Reflector** calls with deviation, staleness, an optional secondary cross-check, SDEX liquidity
  checks and an automatic circuit breaker.
- [Alula](https://alula-docs.pages.dev/tech-docs/risk-management/oracle) (a Stellar lending protocol) offers an
  **aggregated oracle** for its markets: a median across SEP-40 sources, with staleness checks and a circuit breaker.
  Chainlink, RedStone and Soroswap reach it through Alula's own SEP-40 adapter contracts.

Price Guard is different in four ways:

- it reads **SEP-40, Chainlink and RedStone natively in one contract**, with no adapter contracts;
- it enforces a **quorum** (`min_sources`: "N of M must be fresh and agree"), so it never quietly falls back to a
  single oracle;
- it's a **deployed shared contract** that any app can call, not part of one protocol;
- it gives a **typed reason for every refusal**, a public `rejected` event and per-source `inspect`, plus a dashboard.

It does **not** have liquidity checks or an automatic circuit breaker. `safe-oracle` has both, and Alula has a
breaker. The approaches can be combined.

## Architecture

```
            ┌──────────────┐                       ┌───────────────────┐
consumer ──►│ price-guard  │──lastprice(asset)────►│ Reflector (SEP-40)│
contract    │  per-asset   │──latest_round(id,18)─►│ Chainlink (I256)  │
 price()    │  config,     │──read_price_and_ts()─►│ RedStone (U256,ms)│
            │  quorum,     │                       └───────────────────┘
            │  median,     │
dashboard ─►│  events      │
 inspect()/ └──────────────┘
 check()
```

```
contracts/
  price-guard/        main contract (src/lib.rs), unit tests (src/test.rs), mixed-interface tests (src/test_multi.rs),
                      property tests (src/proptests.rs)
  consumer-example/   "max borrow" check for a lending app; refuses when the guard refuses
  mock-oracle/        TEST/DEMO ONLY: SEP-40 oracle whose price, time, decimals and outage can be set
  mock-chainlink/     TEST/DEMO ONLY: Chainlink-proxy look-alike (latest_round, I256, 18 decimals)
  mock-redstone/      TEST/DEMO ONLY: RedStone-feed look-alike (read_price_and_timestamp, U256, 8 decimals, ms)
video/                75 s captioned concept explainer (video/README.md)
web/                  read-only dashboard (Vite + React + TypeScript, @stellar/stellar-sdk), no wallet
scripts/              deploy.sh, refresh-mocks.sh (testnet only)
```

## How to run

Requirements: Rust (≥ 1.91), Node ≥ 22.12. To build the wasm and deploy you also need `stellar-cli` 30.0.1 and the
`wasm32v1-none` target (see the official Stellar docs). `stellar contract build` was verified on 2026-12-16.

```bash
# 1. contract tests (no network needed): 59 tests
cargo test
stellar contract build        # wasm for all 5 contracts

# 2. dashboard (reads a deployed guard; set web/.env first, see web/.env.example)
npm run demo
```

Testnet deployment (burner identity only):

```bash
stellar keys generate pg-burner --network testnet --fund   # fresh burner, Friendbot-funded
cp .env.example .env                                        # holds the identity NAME, no secret
scripts/deploy.sh                                           # builds, deploys, configures, writes web/.env
npm run demo
```

## Testnet deployment

_Not deployed yet._ The contract IDs and transaction hashes will be added here after the owner's testnet deploy.
No IDs in this repository are invented.

## What is real and what is mocked

- **Real:** the contract logic and all 59 tests (unit, property-based with `proptest`, mixed-interface, consumer
  integration). They run against the real Soroban host in `cargo test`. The wasm builds with `stellar contract build`.
- **Real testnet feed IDs** from the official docs are wired into `scripts/deploy.sh` as the `BTC_LIVE` asset:
  Reflector external CEX/DEX `CCYOZJCO…RN63` (SEP-40), the Chainlink proxy `CBUF6IAD…K6O4` with BTC/USD
  `data_id 01a0b4d9…`, and the RedStone BTC/USD feed `CA4ANRUJ…PC3L`. The real readings will appear here after the deploy.
- **Mocked:** in tests and in the `BTC_DEMO` asset, the three oracles are look-alike mocks (one per interface), so we
  can show stale, jumping and failing feeds on demand. The deploy script never mixes mocks with real feeds.

## Highlights

- **Working product:** a small, fully tested contract with one clear job, an example consumer and a dashboard.
- **Innovation:** one shared contract that reads three different oracle interfaces natively, enforces a quorum and
  publishes why it refused, instead of per-app single-feed checks or one adapter contract per oracle. See [WHY.md](WHY.md).
- **Market fit:** every Soroban lending, CDP or perps protocol needs it. It is also one reviewed component
  for auditors.
- **Code quality:** checked math, no `unwrap` on external data, typed errors, `clippy -D warnings`,
  property tests, independent review (see SECURITY.md).

## Notes

- Median of an even count is the mean of the two middle values, rounded down.
- Drop mode uses a single pass: outliers are measured against the first median, then the median is recomputed
  from the remaining sources. With 2 feeds that disagree, both are outliers, so the result is a rejection.
- `inspect` ignores the pause flag on purpose (it is for debugging). `price` and `check` respect it.

License: Apache-2.0.
