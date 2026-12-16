#!/usr/bin/env bash
# OWNER STEP — deploys Price Guard to Stellar TESTNET.
# Status: updated 2026-12-16 for 3 oracle interfaces. `stellar contract build` verified in the build
# machine (stellar-cli 30.0.1); the deploy itself NOT yet run (needs your burner identity + RPC).
#
# Key handling: .env holds only the NAME of a stellar-cli identity (no secret key in .env).
# Create a fresh burner once:   stellar keys generate pg-burner --network testnet --fund
#
#   1. builds the contracts (before any env is read)
#   2. deploys price-guard (admin = the identity's address)
#   3. BTC_DEMO: deploys 3 mock oracles (DEMO ONLY, clearly labelled), one per interface
#      (SEP-40, Chainlink-style, RedStone-style), so the refusal demo is fully controllable
#   4. BTC_LIVE: the REAL testnet feeds — Reflector (SEP-40) + Chainlink + RedStone — never mixed
#      with mocks, so mocks can't outvote a real oracle. Set LIVE=0 in .env to skip.
#   5. deploys the consumer example
#   6. writes deployments/testnet.env (public IDs) and web/.env
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh

stellar contract build
W=target/wasm32v1-none/release

ACCOUNT=$(env_get STELLAR_ACCOUNT)
RPC=$(env_get STELLAR_RPC_URL)
PASS=$(env_get STELLAR_NETWORK_PASSPHRASE)
PUBLIC_RPC=$(env_get PUBLIC_RPC_URL)
LIVE=$(env_get LIVE); LIVE=${LIVE:-1}
# Real testnet IDs (public). Source: developers.stellar.org/docs/data/oracles/oracle-providers,
# docs.chain.link/data-feeds/stellar, redstone stellar-connector. Override in .env if they change.
REFLECTOR=$(env_get REFLECTOR_TESTNET_ID);          REFLECTOR=${REFLECTOR:-CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63}
CL_PROXY=$(env_get CHAINLINK_PROXY_TESTNET_ID);      CL_PROXY=${CL_PROXY:-CBUF6IADAWPWIDWRTHJNINKXHG2UTIQ6TU2F2HRAXWAI7OT3KJPKK6O4}
CL_BTC=$(env_get CHAINLINK_BTC_USD_DATA_ID);         CL_BTC=${CL_BTC:-01a0b4d920000332000000000000000000000000000000000000000000000000}
RS_BTC=$(env_get REDSTONE_BTC_TESTNET_ID);           RS_BTC=${RS_BTC:-CA4ANRUJLWRNEY6JT46LP2O7YM2R7HJWYWWIQUPW3WQEYXTV7GHIPC3L}
LIVE_MAX_AGE=$(env_get LIVE_MAX_AGE_SECS);           LIVE_MAX_AGE=${LIVE_MAX_AGE:-3600}

: "${ACCOUNT:?set STELLAR_ACCOUNT (identity name) in .env}" "${RPC:?set STELLAR_RPC_URL}" "${PASS:?set STELLAR_NETWORK_PASSPHRASE}"
[[ "$ACCOUNT" =~ ^S ]] && { echo "STELLAR_ACCOUNT looks like a secret key. Use an identity name instead."; exit 1; }
[[ "$PASS" == *"Test SDF Network"* ]] || { echo "Refusing: TESTNET only."; exit 1; }
for id in "$REFLECTOR" "$CL_PROXY" "$RS_BTC"; do is_contract_id "$id" || { echo "not a contract ID: $id"; exit 1; }; done
[[ "$CL_BTC" =~ ^[0-9a-f]{64}$ ]] || { echo "CHAINLINK_BTC_USD_DATA_ID must be 64 hex chars"; exit 1; }
[[ "$LIVE_MAX_AGE" =~ ^[0-9]+$ ]] || { echo "LIVE_MAX_AGE_SECS must be an integer"; exit 1; }

S=(--source-account "$ACCOUNT" --rpc-url "$RPC" --network-passphrase "$PASS")
ADMIN=$(stellar keys address "$ACCOUNT")
deploy() { stellar contract deploy "${S[@]}" --wasm "$W/$1.wasm" -- "${@:2}"; }
invoke() { stellar contract invoke "${S[@]}" --id "$1" -- "${@:2}"; }

GUARD=$(deploy price_guard --admin "$ADMIN");       is_contract_id "$GUARD" || exit 1
echo "price-guard: $GUARD"

# ---- BTC_DEMO: one mock per interface (DEMO ONLY) ----
NOW=$(date +%s)
M_SEP40=$(deploy mock_oracle --admin "$ADMIN" --decimals 14); is_contract_id "$M_SEP40" || exit 1
M_CL=$(deploy mock_chainlink --admin "$ADMIN");               is_contract_id "$M_CL" || exit 1
M_RS=$(deploy mock_redstone --admin "$ADMIN");                is_contract_id "$M_RS" || exit 1
echo "mock SEP-40 (DEMO ONLY): $M_SEP40"; echo "mock Chainlink (DEMO ONLY): $M_CL"; echo "mock RedStone (DEMO ONLY): $M_RS"
scripts/refresh-mocks.sh --ids "$M_SEP40" "$M_CL" "$M_RS" "$CL_BTC"

DEMO_FEEDS="[{\"oracle\":\"$M_SEP40\",\"source\":{\"Sep40\":{\"Other\":\"BTC\"}},\"timestamp_ms\":false},\
{\"oracle\":\"$M_CL\",\"source\":{\"Chainlink\":\"$CL_BTC\"},\"timestamp_ms\":false},\
{\"oracle\":\"$M_RS\",\"source\":\"RedStone\",\"timestamp_ms\":true}]"
# 1 h max age for the demo (run scripts/refresh-mocks.sh to keep it fresh during recording)
invoke "$GUARD" set_asset --asset_id BTC_DEMO --config \
  "{\"feeds\":$DEMO_FEEDS,\"max_age_secs\":3600,\"max_deviation_bps\":100,\"min_sources\":2,\"drop_outliers\":false,\"decimals\":7}"
ASSETS=BTC_DEMO

# ---- BTC_LIVE: real testnet oracles, three different interfaces ----
if [ "$LIVE" = "1" ]; then
  LIVE_FEEDS="[{\"oracle\":\"$REFLECTOR\",\"source\":{\"Sep40\":{\"Other\":\"BTC\"}},\"timestamp_ms\":false},\
{\"oracle\":\"$CL_PROXY\",\"source\":{\"Chainlink\":\"$CL_BTC\"},\"timestamp_ms\":false},\
{\"oracle\":\"$RS_BTC\",\"source\":\"RedStone\",\"timestamp_ms\":true}]"
  # 2 of 3 must be fresh and within 1 % of the median; a single odd source is dropped, not trusted.
  invoke "$GUARD" set_asset --asset_id BTC_LIVE --config \
    "{\"feeds\":$LIVE_FEEDS,\"max_age_secs\":$LIVE_MAX_AGE,\"max_deviation_bps\":100,\"min_sources\":2,\"drop_outliers\":true,\"decimals\":7}"
  ASSETS="BTC_DEMO,BTC_LIVE"
  echo "BTC_LIVE: first look at every source:"
  stellar contract invoke "${S[@]}" --send=no --id "$GUARD" -- inspect --asset_id BTC_LIVE || true
fi

CONSUMER=$(deploy consumer_example --guard "$GUARD"); is_contract_id "$CONSUMER" || exit 1
echo "consumer-example: $CONSUMER"

mkdir -p deployments
cat > deployments/testnet.env <<OUT
# Public contract IDs (safe to commit). Written by scripts/deploy.sh on $(date -u +%FT%TZ)
GUARD=$GUARD
CONSUMER=$CONSUMER
MOCK_SEP40=$M_SEP40
MOCK_CHAINLINK=$M_CL
MOCK_REDSTONE=$M_RS
CHAINLINK_BTC_USD_DATA_ID=$CL_BTC
LIVE_REFLECTOR=$REFLECTOR
LIVE_CHAINLINK_PROXY=$CL_PROXY
LIVE_REDSTONE_BTC=$RS_BTC
OUT
# Only a PUBLIC (key-less) RPC URL goes into the browser bundle.
cat > web/.env <<OUT
VITE_RPC_URL=${PUBLIC_RPC:-https://soroban-testnet.stellar.org}
VITE_NETWORK_PASSPHRASE=$PASS
VITE_GUARD_ID=$GUARD
VITE_ASSETS=$ASSETS
OUT

cat <<OUT

Done. IDs saved in deployments/testnet.env — paste them into README.md → "Testnet deployment".
Demo a refusal (the Chainlink-style mock jumps to \$120,000, then a real check leaves an on-chain 'rejected' event):
  scripts/refresh-mocks.sh 120000
  stellar contract invoke --source-account $ACCOUNT --rpc-url \$RPC --network-passphrase "\$PASS" --send=yes --id $GUARD -- check --asset_id BTC_DEMO
Back to normal: scripts/refresh-mocks.sh
OUT
