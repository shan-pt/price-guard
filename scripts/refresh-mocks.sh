#!/usr/bin/env bash
# DEMO ONLY: re-stamp the 3 mock oracles (SEP-40, Chainlink-style, RedStone-style) with the current time.
# Usage: scripts/refresh-mocks.sh [CHAINLINK_MOCK_USD]
#   no arg  → all three agree: $86,400 / $86,410 / $86,390 → BTC_DEMO is Safe at $86,400
#   120000  → the Chainlink-style mock jumps to $120,000 → BTC_DEMO is Rejected (Deviation)
# (deploy.sh calls it with --ids <sep40> <chainlink> <redstone> <data_id> before deployments/testnet.env exists)
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh
ACCOUNT=$(env_get STELLAR_ACCOUNT); RPC=$(env_get STELLAR_RPC_URL); PASS=$(env_get STELLAR_NETWORK_PASSPHRASE)
if [ "${1:-}" = "--ids" ]; then
  M_SEP40=$2; M_CL=$3; M_RS=$4; DATA_ID=$5; shift 5
else
  [ -f deployments/testnet.env ] || { echo "Run scripts/deploy.sh first."; exit 1; }
  get() { grep "^$1=" deployments/testnet.env | cut -d= -f2; }
  M_SEP40=$(get MOCK_SEP40); M_CL=$(get MOCK_CHAINLINK); M_RS=$(get MOCK_REDSTONE); DATA_ID=$(get CHAINLINK_BTC_USD_DATA_ID)
fi
for m in "$M_SEP40" "$M_CL" "$M_RS"; do is_contract_id "$m" || { echo "bad mock id: $m"; exit 1; }; done
[[ "$DATA_ID" =~ ^[0-9a-f]{64}$ ]] || { echo "bad data id"; exit 1; }
CL_USD="${1:-86410}"
[[ "$CL_USD" =~ ^[0-9]+$ ]] || { echo "price must be a whole number of USD"; exit 1; }
NOW=$(date +%s)
S=(--source-account "$ACCOUNT" --rpc-url "$RPC" --network-passphrase "$PASS")
z() { printf '%s%0*d' "$1" "$2" 0; }   # $1 followed by $2 zeros
# SEP-40 mock: 14 decimals, seconds
stellar contract invoke "${S[@]}" --id "$M_SEP40" -- set_price --asset '{"Other":"BTC"}' --price "$(z 86400 14)" --timestamp "$NOW" >/dev/null
# Chainlink-style mock: I256 at 18 decimals, seconds
stellar contract invoke "${S[@]}" --id "$M_CL" -- set_round --data_id "$DATA_ID" --answer "$(z "$CL_USD" 18)" --timestamp "$NOW" >/dev/null
# RedStone-style mock: U256 at 8 decimals, MILLISECONDS
stellar contract invoke "${S[@]}" --id "$M_RS" -- set_value --price "$(z 86390 8)" --timestamp_ms "$((NOW * 1000))" >/dev/null
echo "mocks @ $NOW: SEP-40 \$86400 | Chainlink-style \$$CL_USD | RedStone-style \$86390"
