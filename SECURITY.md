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
| One oracle counted twice to fake a quorum | config refuses duplicate oracle addresses | `rejects_invalid_configs` |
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
   `FutureTimestamp`) but silently loses that source. Check each provider's docs.
7. **Mock oracle** (`contracts/mock-oracle`) is admin-settable on purpose. It is for tests and the demo only.
8. **Not yet built to wasm or deployed** from this repo's build machine (no wasm target there). The owner deploys
   with `scripts/deploy.sh`.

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
