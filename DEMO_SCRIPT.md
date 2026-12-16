# Demo script (2–3 min)

The owner records this after the testnet deploy. Show only real results. If a step fails on camera, show the
failure and do not edit it out to look like a success.

Before recording: run `scripts/refresh-mocks.sh` (the demo asset's max age is 1 h), then run `npm run demo`.

| Time | Screen | Say |
|---|---|---|
| 0:00–0:20 | Title slide / README top | "Stellar has six oracles, and they all speak different languages. Most apps trust one and hope it's fresh. Price Guard is one shared contract that reads Reflector, Chainlink and RedStone, each in its own interface, and gives you one price you can act on, or a clear refusal." |
| 0:20–0:45 | Dashboard, asset **BTC_LIVE**, Interface column | "These are the real testnet oracles: Reflector through SEP-40, Chainlink through `latest_round`, RedStone through its own feed. Different decimals, different time units, one checked price." Say only what the screen shows. If a source is Stale or Missing, say so: "this is the guard doing its job." |
| 0:45–1:05 | Dashboard, asset **BTC_DEMO**, green SAFE | "To show refusals on demand, BTC_DEMO uses one look-alike mock per interface. All three agree, so the median is $86,400 from three sources." |
| 1:05–1:30 | Terminal: `scripts/refresh-mocks.sh 120000` → dashboard refresh → red REJECTED | "Now the Chainlink-style feed jumps to $120,000, like a broken or manipulated oracle. The guard refuses: sources disagree. The row shows exactly which feed is the outlier." |
| 1:30–1:50 | Terminal: `stellar contract invoke --send=yes ... check --asset_id BTC_DEMO` → dashboard "Recent on-chain refusals" + explorer link of the tx | "Sent as a transaction, `check` leaves a public on-chain record of the refusal, so anyone can audit when and why prices were refused." |
| 1:50–2:10 | Code: `consumer-example/src/lib.rs` `max_borrow` | "Integrating it is one cross-contract call. While the guard refuses, this lending example refuses too. It can't borrow against a bad price." Optionally invoke `max_borrow` and show `PriceRefused`. |
| 2:10–2:30 | Terminal: `cargo test` output | "59 tests, including property tests and mixed-interface tests: a broken or misconfigured oracle never crashes the guard, and with too few fresh sources it refuses instead of trusting one." |
| 2:30–2:45 | `scripts/refresh-mocks.sh` → green again; WHY.md table | "Back to safe. WHY.md compares us honestly with existing projects. Testnet only, with an honest list of limits in SECURITY.md." |

Captions: put the spoken text on screen as subtitles. Do not show any secret key or `.env` file.
