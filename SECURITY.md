# Security — Price Guard

Status: prototype, **testnet only, not audited.** Do not use it with real funds.

## Threat model

| Threat | Mitigation | Test |
|---|---|---|
| One oracle is manipulated (spike) | median of N; strict mode rejects, drop mode removes the outlier; exact bps comparison | `deviation_*`, proptest `guarded_price_invariants` |
| Oracle goes stale (feed stops) | readings older than `max_age_secs` are dropped; `max_age_secs` is capped at 1 day | `stale_feed_*`, `max_age_is_capped` |
| Oracle reports a future timestamp | dropped if more than 60 s ahead | `future_timestamp_dropped`, `small_clock_skew_allowed` |
| Oracle returns 0, a negative price or an overflowing scale | dropped as `Invalid`; checked i128 math | `zero_or_negative_price_is_invalid`, `scale_*` |
| Oracle errors, traps, returns a wrong type or is not a contract | `try_` call → `Missing`, other feeds continue | `broken_oracle_*`, `non_contract_address_is_missing` |
| One oracle counted twice to fake a quorum | config refuses duplicate oracle addresses (also one Chainlink proxy with two feed IDs) | `rejects_invalid_configs`, `same_chainlink_proxy_twice_is_rejected_config` |
| Wrong interface configured for an oracle (e.g. a SEP-40 contract set as Chainlink) | every call is `try_`; a wrong function or return type → `Missing` | `wrong_interface_for_a_contract_is_missing_not_a_crash` |
| Chainlink `I256` / RedStone `U256` value that doesn't fit in `i128` | checked conversion → `Invalid`, never truncated | `chainlink_answer_too_big_for_i128_is_invalid`, `redstone_price_too_big_for_i128_is_invalid` |
| Unknown Chainlink feed ID / feed with no data | proxy error → `Missing` | `chainlink_unknown_feed_id_is_missing` |
| Too few sources left alive | `min_sources` quorum → `NotEnoughSources`, never a silent single-oracle price | `chainlink_outage_is_missing_and_others_still_work`, `stale_chainlink_and_stale_redstone_are_dropped` |
| Unauthorised config change | `admin.require_auth()` on every admin function; two-step admin transfer | `*_without_auth_fails`, `two_step_admin_transfer` |
| Front-running initialisation | admin set in `__constructor` at deploy time (no `init`) | — |
| Consumer acts on a refused price | `price()` fails, so the consumer's call fails; the example consumer returns `PriceRefused` | consumer tests |
| Decimal mismatch in the consumer | consumer reads `decimals` on every call and takes collateral decimals explicitly | `guard_decimals_change_does_not_rescale_result` |
| Contract instance expires | every read extends instance TTL and config TTL (30 days) | `reads_extend_instance_ttl` |
| Emergency | `set_paused(true)` refuses every price | `pause_refuses_everything` |

## Known limitations (honest list)

1. **Failures that `try_` cannot catch.** If an oracle uses up the transaction budget (for example an infinite
   loop) or its instance or code has been archived, the whole guard call fails for that asset. That fails
   *safe* (no price), but it blocks the asset until the admin runs `remove_feed` (or restores the archived
   entry). Upgradeable oracles add the same risk.
2. **Admin is a single key.** For production, use a multisig or governance contract as admin.
3. **The quorum is only as independent as the feeds.** Two oracles that use the same upstream source can both be
   wrong at the same time. Choose feeds from different networks.
4. **`check()` can be called by anyone.** So anyone can add entries to the public refusal log (at their own fee).
   The log shows what the guard refused at that moment. It is not a curated incident list.
5. **Drop mode uses a single pass.** Kept sources can be up to about 2 × `max_deviation_bps` apart. Use strict
   mode for the most conservative behaviour.
6. **Timestamp units.** These are set per feed (`timestamp_ms`). A wrong setting fails safe (`Stale` or
   `FutureTimestamp`) but loses that source (`inspect` shows why). Verified from provider source code on 2026-12-16:
   Reflector `lastprice` returns seconds (it converts internally), Chainlink `Round.timestamp` is Unix seconds, and
   RedStone `package_timestamp` is milliseconds (so `timestamp_ms: true`).
7. **Mock oracles** (`contracts/mock-oracle`, `mock-chainlink`, `mock-redstone`) are admin-settable on purpose.
   They are for tests and the demo only, and are never mixed with real feeds in one asset.
8. **Wasm builds** (`stellar contract build`, stellar-cli 30.0.1, 2026-12-16), but it's **not deployed yet**. The owner
   deploys with `scripts/deploy.sh`. The stellar-cli JSON for the new `Source` enum (`{"Sep40":{"Other":"BTC"}}`,
   `{"Chainlink":"<64 hex>"}`, `"RedStone"`) is checked on the first deploy.
9. **Interfaces are copied, not imported.** The Chainlink and RedStone read functions are declared in `lib.rs` from
   their public source (chainlink-stellar `data_feeds_proxy.rs`, RedStone `stellar-connector`). If a provider
   changes its interface, the guard sees `Missing` (fails safe) until the declaration is updated.
10. **No liquidity checks and no automatic circuit breaker** (see WHY.md). Use a short `max_age_secs`, strict
    mode and `min_sources >= 2` for the most conservative setup.

## Dependency notes

- Rust: `soroban-sdk = 30.0.0` (exact pin; `Cargo.lock` committed), `proptest = 1.12.0` (tests only).
- `cargo audit` (2026-12-15) reports RUSTSEC-2026-0387 (`crypto-bigint` 0.5.5) and RUSTSEC-2026-0620
  (`curve25519-dalek` 4.1.3). Both come in through `soroban-env-host`, the host and test environment of the SDK,
  and are not compiled into the contract wasm. They can only be fixed by an SDK update. There are also two
  "unmaintained" warnings (`chrono`, `paste`) from the same tree.
- Web: exact versions that were at least 14 days old when pinned; `.npmrc` sets `ignore-scripts=true`;
  `npm audit`: 0 vulnerabilities.
- No secrets in the repo. `.env` is git-ignored and holds only a stellar-cli identity *name*. The browser bundle
  gets only a key-less public RPC URL.

## Review

An independent read-only review was done on 2026-12-15. Its 2 high and 5 medium findings were fixed in the commit
"fixes from independent review". The low items are either fixed (exact deviation check, max-age cap, event
paging, shell input validation) or listed above.

## Reporting

Open an issue in this repository. For anything sensitive, use GitHub private vulnerability reporting (Security tab, "Report a vulnerability") instead of a public issue.
