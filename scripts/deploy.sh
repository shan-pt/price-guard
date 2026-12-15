#!/usr/bin/env bash
# OWNER STEP — deploys Price Guard to Stellar TESTNET.
# Status: written 2026-12-15, NOT yet run (the build machine has no wasm target / testnet access).
# Check flags against `stellar --help` (stellar-cli 30.0.1) on first run.
#
# Key handling: .env holds only the NAME of a stellar-cli identity (no secret key in .env).
# Create a fresh burner once:   stellar keys generate pg-burner --network testnet --fund
#
#   1. builds the contracts (before any env is read)
#   2. deploys price-guard (admin = the identity's address)
#   3. deploys 3 mock oracles (DEMO ONLY, clearly labelled) and configures asset XLM_DEMO
#   4. if REFLECTOR_TESTNET_ID is set: configures asset XLM_LIVE with that real feed ONLY
#      (never mixed with the mocks, so mocks can't outvote a real oracle)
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
REFLECTOR=$(env_get REFLECTOR_TESTNET_ID)
: "${ACCOUNT:?set STELLAR_ACCOUNT (identity name) in .env}" "${RPC:?set STELLAR_RPC_URL}" "${PASS:?set STELLAR_NETWORK_PASSPHRASE}"
[[ "$ACCOUNT" =~ ^S ]] && { echo "STELLAR_ACCOUNT looks like a secret key. Use an identity name instead."; exit 1; }
[[ "$PASS" == *"Test SDF Network"* ]] || { echo "Refusing: TESTNET only."; exit 1; }
if [ -n "$REFLECTOR" ] && ! is_contract_id "$REFLECTOR"; then echo "REFLECTOR_TESTNET_ID is not a contract ID"; exit 1; fi

S=(--source-account "$ACCOUNT" --rpc-url "$RPC" --network-passphrase "$PASS")
ADMIN=$(stellar keys address "$ACCOUNT")
deploy() { stellar contract deploy "${S[@]}" --wasm "$W/$1.wasm" -- "${@:2}"; }
invoke() { stellar contract invoke "${S[@]}" --id "$1" -- "${@:2}"; }

GUARD=$(deploy price_guard --admin "$ADMIN");       is_contract_id "$GUARD" || exit 1
echo "price-guard: $GUARD"

NOW=$(date +%s)
MOCKS=()
FEEDS=""
for i in 1 2 3; do
  M=$(deploy mock_oracle --admin "$ADMIN" --decimals 7); is_contract_id "$M" || exit 1
  MOCKS+=("$M")
  P=$(( 1000000 + (i - 2) * 5000 ))   # 0.0995 / 0.1000 / 0.1005 → agree within 1 %
  invoke "$M" set_price --asset '{"Other":"XLM"}' --price "$P" --timestamp "$NOW" >/dev/null
  FEEDS+="{\"oracle\":\"$M\",\"asset\":{\"Other\":\"XLM\"},\"timestamp_ms\":false},"
  echo "mock-oracle-$i (DEMO ONLY): $M"
done
# 1 h max age for the demo (run scripts/refresh-mocks.sh to keep it fresh during recording)
invoke "$GUARD" set_asset --asset_id XLM_DEMO --config \
  "{\"feeds\":[${FEEDS%,}],\"max_age_secs\":3600,\"max_deviation_bps\":200,\"min_sources\":2,\"drop_outliers\":false,\"decimals\":7}"
ASSETS=XLM_DEMO

if [ -n "$REFLECTOR" ]; then
  # Timestamp unit (s vs ms) and asset key: VERIFY against Reflector docs before relying on it.
  invoke "$GUARD" set_asset --asset_id XLM_LIVE --config \
    "{\"feeds\":[{\"oracle\":\"$REFLECTOR\",\"asset\":{\"Other\":\"XLM\"},\"timestamp_ms\":false}],\"max_age_secs\":900,\"max_deviation_bps\":200,\"min_sources\":1,\"drop_outliers\":false,\"decimals\":7}"
  ASSETS="XLM_DEMO,XLM_LIVE"
fi

CONSUMER=$(deploy consumer_example --guard "$GUARD"); is_contract_id "$CONSUMER" || exit 1
echo "consumer-example: $CONSUMER"

mkdir -p deployments
cat > deployments/testnet.env <<OUT
# Public contract IDs (safe to commit). Written by scripts/deploy.sh on $(date -u +%FT%TZ)
GUARD=$GUARD
CONSUMER=$CONSUMER
MOCK_1=${MOCKS[0]}
MOCK_2=${MOCKS[1]}
MOCK_3=${MOCKS[2]}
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
Demo a refusal (mock 3 jumps +50 %, then a real check leaves an on-chain 'rejected' event):
  scripts/refresh-mocks.sh 1500000
  stellar contract invoke --source-account $ACCOUNT --rpc-url \$RPC --network-passphrase "\$PASS" --send=yes --id $GUARD -- check --asset_id XLM_DEMO
Back to normal: scripts/refresh-mocks.sh
OUT
