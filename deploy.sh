#!/usr/bin/env bash
# Deploy OrbitSplit to Stellar testnet (free, no mainnet funds ever).
# Usage: ./deploy.sh  — run from this directory (stellar-full-orbit/).
set -euo pipefail
export PATH="$HOME/.cargo/bin:$HOME/tools:$PATH"
cd "$(dirname "$0")"

echo "== build =="
cd orbitsplit
stellar contract build
cd ..

WASM="orbitsplit/target/wasm32v1-none/release/orbitsplit.wasm"
# The Stellar CLI cannot use this VM's egress proxy, so RPC goes through a
# local relay (relay.py) that tunnels to soroban-testnet.stellar.org.
# Override with RPC_URL env var if the relay is not needed.
RPC_URL="${RPC_URL:-http://127.0.0.1:8080}"
echo "== deployer identity (testnet, friendbot-funded) =="
if ! stellar keys ls 2>/dev/null | grep -q '^deployer'; then
  stellar keys generate deployer --network testnet --fund
else
  echo "deployer key already exists"
fi
stellar keys address deployer

echo "== native XLM asset contract id (testnet) =="
SAC=$(stellar contract id asset --asset native --network testnet)
echo "SAC: $SAC"

echo "== deploy (rpc: $RPC_URL) =="
CONTRACT_ID=$(stellar contract deploy \
  --wasm "$WASM" \
  --source-account deployer \
  --network testnet \
  --rpc-url "$RPC_URL" --network-passphrase "Test SDF Network ; September 2015" \
  --alias orbitsplit)
echo "CONTRACT_ID: $CONTRACT_ID"

echo "== init (bind XLM SAC) =="
stellar contract invoke \
  --id orbitsplit \
  --network testnet \
  --rpc-url "$RPC_URL" --network-passphrase "Test SDF Network ; September 2015" \
  --source-account deployer \
  -- init --token "$SAC" || echo "(init may already have run)"

echo "== verify: token() =="
stellar contract invoke --id orbitsplit --network testnet --rpc-url "$RPC_URL" --network-passphrase "Test SDF Network ; September 2015" --source-account deployer -- token

echo "$CONTRACT_ID" > .contract-id
echo "$SAC" > .sac-id
echo "Saved contract id to .contract-id"
