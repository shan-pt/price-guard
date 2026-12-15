#!/usr/bin/env bash
# OWNER STEP — deploys Price Guard to Stellar TESTNET with a burner key from .env.
# Status: written 2026-12-15, NOT yet run (the build machine has no wasm target / testnet access).
# Check flags against `stellar --help` (stellar-cli 30.0.1) on first run.
#
# What it does:
#   1. builds the three contracts to wasm
#   2. deploys price-guard (admin = ADMIN_ADDRESS)
#   3. deploys 3 mock oracles (DEMO ONLY, clearly labelled) so refusals can be shown live
#   4. configures asset XLM: the 3 mocks (+ Reflector testnet if REFLECTOR_TESTNET_ID is set)
#   5. deploys the consumer example pointing at the guard
#   6. prints contract IDs and writes web/.env for the dashboard
set -euo pipefail
cd "$(dirname "$0")/.."

[ -f .env ] || { echo "Missing .env — copy .env.example and fill it in."; exit 1; }
set -a; source .env; set +a
: "${STELLAR_ACCOUNT:?set in .env}" "${STELLAR_RPC_URL:?set in .env}" \
  "${STELLAR_NETWORK_PASSPHRASE:?set in .env}" "${ADMIN_ADDRESS:?set in .env}"
case "$STELLAR_NETWORK_PASSPHRASE" in
  *"Test SDF Network"*) ;;
  *) echo "Refusing: this script is for TESTNET only."; exit 1 ;;
esac
export STELLAR_ACCOUNT STELLAR_RPC_URL STELLAR_NETWORK_PASSPHRASE

stellar contract build
W=target/wasm32v1-none/release

deploy() { stellar contract deploy --wasm "$W/$1.wasm" -- "${@:2}"; }

GUARD=$(deploy price_guard --admin "$ADMIN_ADDRESS")
echo "price-guard: $GUARD"

NOW=$(date +%s)
FEEDS=""
for i in 1 2 3; do
  M=$(deploy mock_oracle --admin "$ADMIN_ADDRESS" --decimals 7)
  echo "mock-oracle-$i (DEMO ONLY): $M"
  # 0.1000000, 0.1005000, 0.0995000 → agree within 1 %
  P=$(( 1000000 + (i - 2) * 5000 ))
  stellar contract invoke --id "$M" -- set_price --asset '{"Other":"XLM"}' --price "$P" --timestamp "$NOW" >/dev/null
  FEEDS="$FEEDS{\"oracle\":\"$M\",\"asset\":{\"Other\":\"XLM\"},\"timestamp_ms\":false},"
  eval "MOCK_$i=$M"
done
if [ -n "${REFLECTOR_TESTNET_ID:-}" ]; then
  FEEDS="$FEEDS{\"oracle\":\"$REFLECTOR_TESTNET_ID\",\"asset\":{\"Other\":\"XLM\"},\"timestamp_ms\":false},"
fi
FEEDS="[${FEEDS%,}]"

stellar contract invoke --id "$GUARD" -- set_asset --asset_id XLM --config \
  "{\"feeds\":$FEEDS,\"max_age_secs\":900,\"max_deviation_bps\":200,\"min_sources\":2,\"drop_outliers\":false,\"decimals\":7}"

CONSUMER=$(deploy consumer_example --guard "$GUARD")
echo "consumer-example: $CONSUMER"

cat > web/.env <<ENV
VITE_RPC_URL=$STELLAR_RPC_URL
VITE_NETWORK_PASSPHRASE=$STELLAR_NETWORK_PASSPHRASE
VITE_GUARD_ID=$GUARD
VITE_ASSETS=XLM
ENV

cat <<OUT

Done. Paste these into README.md → "Testnet deployment":
  price-guard       $GUARD
  consumer-example  $CONSUMER
  mock-oracle 1..3  $MOCK_1 $MOCK_2 $MOCK_3   (demo only)
Demo a refusal:   stellar contract invoke --id $MOCK_3 -- set_price --asset '{"Other":"XLM"}' --price 1500000 --timestamp \$(date +%s)
Then send a real check (leaves an on-chain 'rejected' event):
                  stellar contract invoke --send=yes --id $GUARD -- check --asset_id XLM
OUT
