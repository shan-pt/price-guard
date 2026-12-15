# Demo script (2–3 min)

The owner records this after the testnet deploy. Show only real results. If a step fails on camera, show the
failure and do not edit it out to look like a success.

Before recording: run `scripts/refresh-mocks.sh` (the demo asset's max age is 1 h), then run `npm run demo`.

| Time | Screen | Say |
|---|---|---|
| 0:00–0:20 | Title slide / README top | "Any Soroban app that lends against a price trusts one oracle and hopes it's fresh. Price Guard is one shared contract that reads several feeds and gives you one price you can act on, or a clear refusal." |
| 0:20–0:45 | Dashboard, asset XLM_DEMO, green SAFE | "Three feeds, each with its age and status. The guard took the median. All are fresh and agree within 2 %." Point at the table: Used / age / normalised price. |
| 0:45–1:15 | Terminal: `scripts/refresh-mocks.sh 1500000` → dashboard refresh → red REJECTED | "Now one feed jumps 50 %, like a manipulated or broken oracle. The guard refuses: sources disagree. The row shows exactly which feed is the outlier." |
| 1:15–1:40 | Terminal: `stellar contract invoke --send=yes ... check --asset_id XLM_DEMO` → dashboard "Recent on-chain refusals" + explorer link of the tx | "Sent as a transaction, `check` leaves a public on-chain record of the refusal, so anyone can audit when and why prices were refused." |
| 1:40–2:05 | Code: `consumer-example/src/lib.rs` `max_borrow` | "Integrating it is one cross-contract call. While the guard refuses, this lending example refuses too. It can't borrow against a bad price." Optionally invoke `max_borrow` and show `PriceRefused`. |
| 2:05–2:25 | Terminal: `cargo test` output | "42 tests, including property tests: the price is always between the fresh readings, never older than max age, never from fewer than min sources." |
| 2:25–2:40 | `scripts/refresh-mocks.sh` → green again; README "Prior art" | "Back to safe. Open source, testnet only, with an honest list of limitations in SECURITY.md." |

Captions: put the spoken text on screen as subtitles. Do not show any secret key or `.env` file.
