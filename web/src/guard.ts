// Read-only access to a deployed Price Guard contract via RPC *simulation*.
// No wallet, no signing, no secret key: simulations are free and change nothing on-chain.
import {
  Account,
  BASE_FEE,
  Contract,
  Keypair,
  nativeToScVal,
  rpc,
  scValToNative,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";

// Oracle interface of each reading (SourceReading.kind in the contract).
export const KINDS = ["SEP-40 (Reflector-style)", "Chainlink", "RedStone"] as const;

export const STATUS = ["Used", "Missing", "Stale", "Future timestamp", "Invalid", "Outlier"] as const;

export const REASONS: Record<number, string> = {
  1: "Unknown asset",
  2: "Paused",
  3: "Not enough fresh sources",
  4: "Sources disagree (deviation)",
  5: "Invalid config",
  6: "No pending admin",
};

export interface SourceReading {
  oracle: string;
  kind: number;
  status: number;
  rawPrice: bigint;
  price: bigint;
  timestamp: bigint;
}

export type CheckResult =
  | { kind: "safe"; price: bigint; decimals: number; timestamp: bigint; sourcesUsed: number }
  | { kind: "rejected"; reason: number; freshSources: number; outliers: number };

export interface Config {
  rpcUrl: string;
  passphrase: string;
  guardId: string;
}

// A throwaway public key used only as the "source" field of simulated transactions.
// It never signs anything and does not need to exist on the network.
const SIM_SOURCE = Keypair.random().publicKey();

async function simulate(cfg: Config, method: string, args: xdr.ScVal[]): Promise<unknown> {
  const server = new rpc.Server(cfg.rpcUrl, { allowHttp: /^http:\/\/(localhost|127\.0\.0\.1)(:|\/|$)/.test(cfg.rpcUrl) });
  const tx = new TransactionBuilder(new Account(SIM_SOURCE, "0"), {
    fee: BASE_FEE,
    networkPassphrase: cfg.passphrase,
  })
    .addOperation(new Contract(cfg.guardId).call(method, ...args))
    .setTimeout(30)
    .build();
  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) throw new Error(simErrorText(sim.error));
  if (!sim.result) throw new Error("Simulation returned no result");
  return scValToNative(sim.result.retval);
}

function simErrorText(e: string): string {
  // Contract errors look like "Error(Contract, #3)"; map the code to a readable reason.
  const m = /Error\(Contract, #(\d+)\)/.exec(e);
  if (m) return REASONS[Number(m[1])] ?? `Contract error #${m[1]}`;
  return e.split("\n")[0];
}

const sym = (s: string) => nativeToScVal(s, { type: "symbol" });

export async function inspect(cfg: Config, asset: string): Promise<SourceReading[]> {
  const rows = (await simulate(cfg, "inspect", [sym(asset)])) as Array<Record<string, unknown>>;
  return rows.map((r) => ({
    oracle: String(r.oracle),
    kind: Number(r.kind),
    status: Number(r.status),
    rawPrice: BigInt(r.raw_price as bigint),
    price: BigInt(r.price as bigint),
    timestamp: BigInt(r.timestamp as bigint),
  }));
}

export async function check(cfg: Config, asset: string): Promise<CheckResult> {
  // scValToNative turns a contracttype enum into [variantName, value]
  const [variant, v] = (await simulate(cfg, "check", [sym(asset)])) as [string, Record<string, unknown>];
  if (variant === "Safe") {
    return {
      kind: "safe",
      price: BigInt(v.price as bigint),
      decimals: Number(v.decimals),
      timestamp: BigInt(v.timestamp as bigint),
      sourcesUsed: Number(v.sources_used),
    };
  }
  return {
    kind: "rejected",
    reason: Number(v.reason),
    freshSources: Number(v.fresh_sources),
    outliers: Number(v.outliers),
  };
}

export interface AssetRules {
  maxAgeSecs: number;
  maxDeviationBps: number;
  minSources: number;
  dropOutliers: boolean;
  feeds: number;
}

/** The asset's configuration (quorum, max age, allowed deviation), read with `get_asset`. */
export async function getAsset(cfg: Config, asset: string): Promise<AssetRules> {
  const c = (await simulate(cfg, "get_asset", [sym(asset)])) as Record<string, unknown>;
  return {
    maxAgeSecs: Number(c.max_age_secs),
    maxDeviationBps: Number(c.max_deviation_bps),
    minSources: Number(c.min_sources),
    dropOutliers: Boolean(c.drop_outliers),
    feeds: (c.feeds as unknown[]).length,
  };
}

export interface RejectedEvent {
  ledger: number;
  time: string;
  asset: string;
  reason: number;
  txHash: string;
}

/** Most recent `guard/rejected` events (only those sent as real transactions are on-chain).
 *  getEvents reads forward from startLedger, so page through to the end and keep the newest. */
export async function recentRejections(cfg: Config, keep = 50): Promise<RejectedEvent[]> {
  const server = new rpc.Server(cfg.rpcUrl, { allowHttp: /^http:\/\/(localhost|127\.0\.0\.1)(:|\/|$)/.test(cfg.rpcUrl) });
  const latest = await server.getLatestLedger();
  const filters: rpc.Api.EventFilter[] = [
    {
      type: "contract",
      contractIds: [cfg.guardId],
      topics: [[sym("guard").toXDR("base64"), sym("rejected").toXDR("base64"), "*"]],
    },
  ];
  // The RPC scans a limited ledger window per request, so a page can be empty (or short) while newer events
  // still exist. Keep paging until the cursor has reached the latest ledger. Cursor = TOID: ledger << 32.
  const cursorLedger = (c: string) => Number(BigInt(c.split("-")[0]) >> 32n);
  let all: rpc.Api.EventResponse[] = [];
  let res = await server.getEvents({ startLedger: Math.max(1, latest.sequence - 17_280), filters, limit: 200 });
  for (let page = 0; page < 40; page++) {
    all = all.concat(res.events).slice(-keep);
    if (!res.cursor || cursorLedger(res.cursor) >= res.latestLedger) break;
    res = await server.getEvents({ cursor: res.cursor, filters, limit: 200 });
  }
  return all
    .map((e) => {
      const data = scValToNative(e.value) as Record<string, unknown>;
      return {
        ledger: e.ledger,
        time: e.ledgerClosedAt,
        asset: String(scValToNative(e.topic[2])),
        reason: Number(data.reason),
        txHash: e.txHash,
      };
    })
    .reverse();
}

/** Format an integer price with `decimals` decimals, without floating point. */
export function formatPrice(v: bigint, decimals: number): string {
  const neg = v < 0n;
  const s = (neg ? -v : v).toString().padStart(decimals + 1, "0");
  const int = s.slice(0, s.length - decimals);
  const frac = decimals > 0 ? "." + s.slice(s.length - decimals) : "";
  return (neg ? "-" : "") + int + frac;
}
