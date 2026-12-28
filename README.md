# Price Guard

**One Soroban contract that turns several oracle feeds (Reflector/SEP-40, Chainlink and RedStone, each in its
own interface) into one quorum-checked price you can act on, or a clear, public refusal.**

> **How it compares:** [WHY.md](WHY.md) has a 2-minute comparison with existing projects (`safe-oracle`, Alula),
> with a proof (test name) for every claim.

**[Live dashboard](https://price-guard-wine.vercel.app/) · [Demo video (2:38)](https://youtu.be/d196XmT6ZEA)** · Stellar testnet only.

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

**One command** (needs only Node ≥ 22.12, with no wallet, no keys and no `.env`):

```bash
npm run demo        # installs web/ deps (no install scripts) and opens the dashboard at http://localhost:5173
```

The dashboard reads the **deployed testnet contract** read-only, through RPC simulation. Pick `BTC_LIVE` (real Reflector +
Chainlink + RedStone) or `BTC_DEMO` (demo mocks). It shows every source, its interface, the verdict, and the
recent on-chain refusals with explorer links.

Contracts (needs Rust ≥ 1.91; for the wasm also `stellar-cli` 30.0.1 and the `wasm32v1-none` target):

```bash
cargo test                    # 59 tests, no network needed
stellar contract build        # wasm for all 5 contracts
```

Verify on-chain yourself (read-only; any testnet account works as `--source-account`):

```bash
stellar contract invoke --network testnet --source-account <your-testnet-identity> --send=no \
  --id CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT -- inspect --asset_id BTC_LIVE
```

### Environment variables (no secrets anywhere)

| Where | Variable | Default | Notes |
|---|---|---|---|
| `web/.env` (optional) | `VITE_RPC_URL` | `https://soroban-testnet.stellar.org` | public RPC, no key (it ends up in the browser) |
| | `VITE_NETWORK_PASSPHRASE` | testnet | |
| | `VITE_GUARD_ID` | the deployed guard above | |
| | `VITE_ASSETS` | `BTC_LIVE,BTC_DEMO` | |
| `.env` (only to deploy your own copy) | `STELLAR_ACCOUNT` | `pg-burner` | the **name** of a stellar-cli identity, never a secret key |
| | `STELLAR_RPC_URL`, `STELLAR_NETWORK_PASSPHRASE` | testnet | deploy refuses non-testnet |
| | `LIVE`, `LIVE_MAX_AGE_SECS`, oracle IDs | see `.env.example` | real feed IDs have built-in defaults |

Deploy your own copy (testnet, fresh burner identity only):

```bash
stellar keys generate pg-burner --network testnet --fund   # key stays inside stellar-cli; you never paste it
cp .env.example .env                                        # holds the identity NAME, no secret
scripts/deploy.sh                                           # builds, deploys, configures, writes web/.env
npm run demo
```

**Live dashboard:** https://price-guard-wine.vercel.app/ · Demo video: https://youtu.be/d196XmT6ZEA. It's a static Vite site (`web/`). On Vercel: import the
repo, set Root Directory = `web`, and leave everything else at the defaults. No environment variables are needed (optional: `VITE_REPO_URL` for
the footer link).

## Testnet deployment

Deployed on **Stellar testnet** on 2026-12-16 (stellar-cli 30.0.1, burner test-only account). All IDs are public;
they are also in [`deployments/testnet.env`](deployments/testnet.env).

| Contract | ID |
|---|---|
| **price-guard** | [`CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT`](https://lab.stellar.org/r/testnet/contract/CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT) |
| consumer-example | [`CCCJRGRRBQEZWLAO73PJ3SIAIP7PSD7ITDPP7WEYYCAIJMJBSZIZQHDY`](https://lab.stellar.org/r/testnet/contract/CCCJRGRRBQEZWLAO73PJ3SIAIP7PSD7ITDPP7WEYYCAIJMJBSZIZQHDY) |
| mock SEP-40 (DEMO ONLY) | `CAHYE3WV6TW6YJ5BIP2H7XC2OOSJCGPYSFGULVA2JMRM57UQ6SZPYRPV` |
| mock Chainlink-style (DEMO ONLY) | `CDUBRXQDHEPTLTHD52HG2BRWLR4ZQNRFN5QCJ667ZKYDOOD3PAQ5A2EO` |
| mock RedStone-style (DEMO ONLY) | `CBMG2TJXPCPNYCF6RZ7WHAQSQJREH6JTPNNFPECLICDHNL7SXESH7YNH` |

**`BTC_LIVE` uses three real testnet oracles, each through its own interface.** First reading after deploy
(`inspect`, 2026-12-16 ~20:49 UTC):

| Oracle | Interface | Raw answer | Normalised (7 dp) | Reported at (UTC) | Status |
|---|---|---|---|---|---|
| Reflector external CEX/DEX `CCYOZJCO…RN63` | SEP-40 `lastprice(Other("BTC"))`, 14 dp | `4375576639411707175` | **$43,755.77** | 20:45:00 | Used |
| Chainlink proxy `CBUF6IAD…K6O4`, BTC/USD `01a0b4d9…` | `latest_round(id, 18)`, `I256` | `43806500000000000000000` | **$43,806.50** | 19:49:44 | Used |
| RedStone BTC feed `CA4ANRUJ…PC3L` | `read_price_and_timestamp()`, `U256`, 8 dp, ms | `4385480000000` | **$43,854.80** | 20:04:10 | Used |

`price("BTC_LIVE")` → **$43,806.50** (the median), `sources_used: 3`. The three sources were within about 0.12 % of
each other. `max_age_secs` for `BTC_LIVE` is 5,400 s, because the Chainlink testnet feed updated about once an hour.
These are testnet prices, so they are not market prices.

The example lending app on the live feed: `max_borrow(BTC_LIVE, 1 BTC, 70 % LTV)` → **$30,664.55**.

**Refusal, recorded on-chain:** the Chainlink-style demo mock was set to $120,000 while the other two said
$86,400 / $86,390. `check(BTC_DEMO)` returned `Rejected { reason: 4 (Deviation), fresh_sources: 3, outliers: 1 }`
and emitted a `rejected` event:
[tx 90729a86…2fead](https://stellar.expert/explorer/testnet/tx/90729a86c9c5b26f7124e384078c6d2e8c309a9fc38882860280c3a801fc2ead).
`price(BTC_DEMO)` failed with `Error(Contract, #4)` until the mock was set back.

Deployment transactions (selection): config `BTC_DEMO`
[a90e24ff…0712](https://stellar.expert/explorer/testnet/tx/a90e24ff3021f7d0e3d2d061e8c1580c72fdc0ffaa432a2699f3aa56d5250712),
config `BTC_LIVE`
[ab57d3fd…a7a](https://stellar.expert/explorer/testnet/tx/ab57d3fd7a36f43a7ebbd84f51c427f9e9be77a39d511f8bd7810691ed0e3a7a).

## What is real and what is mocked

- **Real:** the contract logic and all 59 tests (unit, property-based with `proptest`, mixed-interface, consumer
  integration). They run against the real Soroban host in `cargo test`. The wasm builds with `stellar contract build`.
- **Real testnet oracles:** `BTC_LIVE` reads Reflector (SEP-40), Chainlink and RedStone on testnet. It's deployed, and
  the readings are listed in "Testnet deployment" above.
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
