# Price Guard

**One Soroban contract that turns several oracle feeds into one price you can act on, or a clear refusal.**

Stellar testnet only.

## Problem

Any Soroban app that moves money based on a price (lending, liquidations, stablecoin minting, perps) needs a price
it can trust. Stellar now has several oracle networks, but each app still wires up one feed by hand and writes its
own staleness checks (or forgets to). A single stale or manipulated feed is enough to drain a lending pool.

## Solution

Price Guard is a **shared, deployed guard contract**. An admin sets each asset up once. Then any number of
consumer contracts call `price("XLM")` and get either a checked price or an error.

For each asset it:

1. reads up to 8 SEP-40 oracles (`lastprice` / `decimals`, the interface Reflector uses),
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
| `inspect(asset)` | debugging, UI | every raw reading and why it was used or dropped |

Admin: two-step transfer (`propose_admin` / `accept_admin`), `set_paused`, `set_asset` (checked config),
`remove_asset`, and `remove_feed` for incident response.

### Prior art, and how this differs

[`safe-oracle`](https://crates.io/crates/safe-oracle) (Apache-2.0) is a Rust **library** that each app compiles
in. It guards **one primary Reflector feed**: deviation against the previous price, staleness, an optional single
secondary cross-check, SDEX liquidity checks and a circuit breaker. Price Guard takes a different approach:

- a **deployed shared contract** (one reviewed config per asset that many consumers use), not a per-app library;
- an **N-of-M median across different oracle contracts**, with per-feed scaling and a `min_sources` quorum;
- a **public on-chain refusal log** (`check`) and a dashboard that shows *why* each source was used or dropped.

The two approaches can be combined. `safe-oracle`'s liquidity checks are something Price Guard does not have.

## Architecture

```
            ┌──────────────┐  lastprice/decimals   ┌───────────────────┐
consumer ──►│ price-guard  │──────────────────────►│ oracle A (SEP-40) │
contract    │  per-asset   │──────────────────────►│ oracle B          │
 price()    │  config,     │──────────────────────►│ oracle C ...      │
            │  median,     │                       └───────────────────┘
dashboard ─►│  events      │
 inspect()/ └──────────────┘
 check()
```

```
contracts/
  price-guard/        main contract (src/lib.rs), unit tests (src/test.rs), property tests (src/proptests.rs)
  consumer-example/   "max borrow" check for a lending app; refuses when the guard refuses
  mock-oracle/        TEST/DEMO ONLY: SEP-40 oracle whose price, time, decimals and outage can be set
video/                75 s captioned concept explainer (video/README.md)
web/                  read-only dashboard (Vite + React + TypeScript, @stellar/stellar-sdk), no wallet
scripts/              deploy.sh, refresh-mocks.sh (testnet only)
```

## How to run

Requirements: Rust (≥ 1.91), Node ≥ 22.12. For deployment you also need `stellar-cli` 30.0.1 and the
`wasm32v1-none` target (see the official Stellar docs).

```bash
# 1. contract tests (no network needed)
cargo test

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

- **Real:** the contract logic and all tests (42: unit, property-based with `proptest`, consumer integration).
  They run against the real Soroban host in `cargo test`.
- **Mocked:** in tests and in the `XLM_DEMO` asset, the oracles are `mock-oracle` contracts, so we can show
  stale, jumping and failing feeds on demand. The deploy script never mixes mocks with a real feed.
- **Not done yet:** real testnet feeds (Reflector and others) need contract IDs from the official
  oracle-providers page. The interface code (SEP-40) is in place; the `XLM_LIVE` asset is set up only when
  `REFLECTOR_TESTNET_ID` is given.

## Highlights

- **Working product:** a small, fully tested contract with one clear job, an example consumer and a dashboard.
- **Innovation:** a shared quorum guard with a public refusal log, instead of per-app single-feed checks.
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
