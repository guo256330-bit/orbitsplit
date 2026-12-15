# OrbitSplit — Split XLM payments on Stellar

**Stellar Hacks: Full Orbit entry** · [DoraHacks page](https://dorahacks.io/hackathon/stellar-hacks-full-orbit/detail)

OrbitSplit lets anyone split an XLM payment between friends, teammates or
contributors — on-chain, with no middleman and no custody beyond the split
itself. Create a named split with weighted shares, fund it with XLM, and
anyone can trigger the payout. The Soroban smart contract holds the funds
only until they are distributed.

## How it works

1. **Create a split** — pick an ID (e.g. `hackathon-prize`) and a list of
   recipient addresses with integer share weights (`1:1` = 50/50,
   `2:1:1` = 50/25/25).
2. **Fund it** — deposit any amount of XLM from any wallet. The contract
   holds the funds.
3. **Distribute** — anyone can call `distribute`; every recipient is paid
   their pro-rata share in a single transaction. Integer-division dust
   (stroops) stays in the split for the next distribution.

## Deployed contract (Stellar testnet)

| | |
|---|---|
| **Contract ID** | `CABSADWVEOWNRPW2TAC4BTUSLBZYRL2Z23QFMFNEGNKKQ7FUCOWNF24P` |
| **Deployment tx** | `43f86d1116c477c743a348e0634a546105e952a3e6ae62380d93c4d83e09e8b4` |
| **Init tx (binds XLM SAC)** | `ac5aee05119f2397c7fd756e61c18524f311515f8947f6bede6cf3909162d6b3` |
| **Network** | Stellar Testnet |
| **Token** | Native XLM (Stellar Asset Contract `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC`) |

Verify on [Stellar Expert (testnet)](https://stellar.expert/explorer/testnet/contract/CABSADWVEOWNRPW2TAC4BTUSLBZYRL2Z23QFMFNEGNKKQ7FUCOWNF24P).

## Try it (judges)

**Option A — web app (easiest).** Open the live demo at
https://guo256330-bit.github.io/orbitsplit/ (or `frontend/index.html` in
this repo), connect
[Freighter](https://www.freighter.app/) switched to **Testnet**, and:

1. Create a split — try ID `demo-split`, recipients your own address `:1`
   and a second address `:1`.
2. Deposit some testnet XLM (get free XLM from the
   [Stellar Laboratory friendbot](https://laboratory.stellar.org/#account-creator?network=test)).
3. Click **Distribute** — both recipients receive their share, and the
   transaction hash appears in the Activity log.

Reading the live splits list works without a wallet.

**Option B — CLI.**

```sh
stellar contract invoke --id CABSADWVEOWNRPW2TAC4BTUSLBZYRL2Z23QFMFNEGNKKQ7FUCOWNF24P --network testnet \
  --source-account <your-testnet-identity> -- list_splits
stellar contract invoke --id CABSADWVEOWNRPW2TAC4BTUSLBZYRL2Z23QFMFNEGNKKQ7FUCOWNF24P --network testnet \
  --source-account <your-testnet-identity> -- get_split --id demo-split
```

## Contract API

| Function | Description |
|---|---|
| `init(token)` | One-time setup: bind the XLM Stellar Asset Contract. |
| `token()` | Returns the bound token contract address. |
| `create_split(creator, id, recipients, shares)` | Create a split. `creator` must sign. 1–20 recipients, shares > 0, no duplicates, unique ID. |
| `deposit(id, from, amount)` | Deposit `amount` stroops of XLM from `from` (must sign). Returns the new balance. |
| `distribute(id)` | Pay every recipient their share of the current balance. Returns amounts paid. |
| `get_split(id)` | Read a split's state (recipients, shares, balance, totals). |
| `list_splits()` | All split IDs, in creation order. |

Errors are explicit: `SplitAlreadyExists`, `SplitNotFound`, `InvalidInput`
(bad ID, mismatched/zero/duplicate shares), `EmptyBalance`,
`AlreadyInitialized`, `NotInitialized`.

## Verification (all done on Stellar testnet)

- **Unit tests:** 7/7 pass (`cargo test -p orbitsplit`): equal split,
  uneven shares with 1-stroop dust, multiple deposits, create/deposit/
  distribute validation, init-twice and view functions.
- **On-chain smoke test (CLI):** split `smoke-test` created, 2 XLM deposited,
  distributed 1 XLM each to two recipients; `get_split` shows balance 0,
  received 2 XLM, distributed 2 XLM. Create tx
  `926f66814d35e489ad6fc64219f32129bfc33db61882a424dfeb2e38b1732e39`.
- **Frontend end-to-end test** (`e2e_test.py`, headless Chromium with a
  mocked Freighter signer): connected, created split `e2e-50112`, deposited
  10 XLM, distributed — UI shows balance 0 XLM and 10 XLM distributed, no
  page errors. Verified on-chain afterwards: `get_split e2e-50112` →
  balance 0, received 100000000 stroops, distributed 100000000 stroops.

Demo screenshots from the E2E run (`demo/`):

![Loaded app](demo/01-loaded.png)
![Split created](demo/02-split-created.png)
![Funded with 10 XLM](demo/03-funded.png)
![Distributed](demo/04-distributed.png)

## Repo layout

```
orbitsplit/                  Soroban workspace (Rust)
  contracts/orbitsplit/
    src/lib.rs               Contract implementation
    src/test.rs              Host-side unit tests
frontend/
  index.html                 Web app (plain HTML/JS, Stellar SDK via CDN)
demo/                        Screenshots of the working app (headless E2E run)
e2e_test.py                  Playwright end-to-end test (mocked Freighter)
deploy.sh                    Build + deploy + init on testnet
```

## Build & test locally

Prerequisites: Rust 1.84+ with the `wasm32v1-none` target, and
[Stellar CLI](https://developers.stellar.org/docs/tools/cli) 30+.

```sh
cd orbitsplit
cargo test -p orbitsplit        # unit tests (host-side, no network)
stellar contract build          # -> target/wasm32v1-none/release/orbitsplit.wasm
```

Deploy (testnet only, free via friendbot):

```sh
./deploy.sh
```

Run the frontend end-to-end test (needs a funded testnet keypair; see
`e2e_test.py` header — it drives the real UI in headless Chromium with a
mocked Freighter signer and checks on-chain state):

```sh
E2E_SECRET=S... E2E_PUBKEY=G... CONTRACT_ID=C... python3 e2e_test.py
```

## Why this is useful

Splitting a payment on Stellar today means N manual transfers, or trusting
one person to forward the money. OrbitSplit makes the split itself the
escrow: the rules are fixed when the split is created, anyone can fund it,
anyone can pay it out, and every step is verifiable on-chain. It fits
hackathon prizes, DAO payouts, freelance milestones, group gifts, and
revenue shares — anywhere money arrives in one place and belongs to several
people.

## License

MIT
