# AGENTS.md: Price Guard

Guide for AI coding agents. Human docs: [README.md](README.md). Comparison with prior art: [WHY.md](WHY.md).

## What it is
A Soroban (Stellar) contract that reads one asset's price from **several oracles in their native interfaces**
(SEP-40/Reflector, Chainlink `latest_round`, RedStone `read_price_and_timestamp`), drops stale, future and invalid
readings, needs a **quorum** (`min_sources`), takes the **median**, checks agreement, and returns a price or a
**typed refusal**, with a public `rejected` event. Who it's for: any Soroban lending, CDP, perps or vault protocol.

## Run (no secrets needed)
```bash
npm run demo          # dashboard on the deployed TESTNET guard, read-only, zero config
cargo test            # 59 tests (unit, property-based, mixed-interface, consumer integration)
stellar contract build
```

## Verify on Stellar testnet
- price-guard: `CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT`
- consumer-example: `CCCJRGRRBQEZWLAO73PJ3SIAIP7PSD7ITDPP7WEYYCAIJMJBSZIZQHDY`
- `BTC_LIVE` = real testnet Reflector `CCYOZJCO…RN63` + Chainlink proxy `CBUF6IAD…K6O4` (BTC/USD) + RedStone `CA4ANRUJ…PC3L`
- on-chain refusal tx: `90729a86c9c5b26f7124e384078c6d2e8c309a9fc38882860280c3a801fc2ead`
- full list: `deployments/testnet.env` and README "Testnet deployment"

## Map
| Path | What |
|---|---|
| `contracts/price-guard/src/lib.rs` | the contract (`fetch()` = the three interfaces; `price`, `check`, `inspect`) |
| `contracts/price-guard/src/test_multi.rs` | mixed-interface tests (each WHY.md claim maps to one) |
| `contracts/consumer-example` | lending example that refuses when the guard refuses |
| `contracts/mock-*` | TEST/DEMO-only oracle look-alikes (labelled, never mixed with real feeds) |
| `web/` | read-only dashboard (Vite + React + @stellar/stellar-sdk) |
| `scripts/deploy.sh` | testnet-only deploy (identity name in `.env`, never a key) |
| `video/price-guard-demo.mp4` | 2:38 narrated demo with real testnet results |

## Honest status
Testnet only, not audited, single-key admin. There are no liquidity checks and no automatic circuit breaker (see WHY.md §5).
Testnet prices aren't market prices. The `BTC_DEMO` mocks are only refreshed for demos, so when they're stale the guard
correctly refuses them.
