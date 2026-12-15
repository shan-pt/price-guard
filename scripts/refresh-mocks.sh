#!/usr/bin/env bash
# DEMO ONLY: re-stamp the 3 mock oracles with the current time.
# Optional arg: a price (7 decimals) for mock 3, e.g. 1500000 = 0.15 (a +50 % jump → refusal).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh
[ -f deployments/testnet.env ] || { echo "Run scripts/deploy.sh first."; exit 1; }
ACCOUNT=$(env_get STELLAR_ACCOUNT); RPC=$(env_get STELLAR_RPC_URL); PASS=$(env_get STELLAR_NETWORK_PASSPHRASE)
M1=$(grep '^MOCK_1=' deployments/testnet.env | cut -d= -f2)
M2=$(grep '^MOCK_2=' deployments/testnet.env | cut -d= -f2)
M3=$(grep '^MOCK_3=' deployments/testnet.env | cut -d= -f2)
for m in "$M1" "$M2" "$M3"; do is_contract_id "$m" || { echo "bad id in deployments/testnet.env"; exit 1; }; done
NOW=$(date +%s)
P3="${1:-1005000}"
[[ "$P3" =~ ^[0-9]+$ ]] || { echo "price must be an integer"; exit 1; }
S=(--source-account "$ACCOUNT" --rpc-url "$RPC" --network-passphrase "$PASS")
i=0
for pair in "$M1:995000" "$M2:1000000" "$M3:$P3"; do
  stellar contract invoke "${S[@]}" --id "${pair%%:*}" -- set_price --asset '{"Other":"XLM"}' --price "${pair##*:}" --timestamp "$NOW" >/dev/null
  i=$((i+1)); echo "mock $i → ${pair##*:} @ $NOW"
done
