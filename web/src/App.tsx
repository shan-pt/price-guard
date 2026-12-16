import { useCallback, useEffect, useState } from "react";
import { Networks } from "@stellar/stellar-sdk";
import {
  AssetRules,
  check,
  CheckResult,
  Config,
  formatPrice,
  getAsset,
  inspect,
  REASONS,
  recentRejections,
  RejectedEvent,
  SourceReading,
  STATUS,
} from "./guard";
import { Ruler } from "./Ruler";

const env = import.meta.env;
// Defaults = the public testnet deployment (README "Testnet deployment"), so the dashboard works with no
// .env at all (local `npm run demo` or a static host such as Vercel). These are public IDs, not secrets.
const TESTNET_GUARD = "CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT";
const cfg: Config = {
  rpcUrl: env.VITE_RPC_URL || "https://soroban-testnet.stellar.org",
  passphrase: env.VITE_NETWORK_PASSPHRASE || Networks.TESTNET,
  guardId: env.VITE_GUARD_ID || TESTNET_GUARD,
};
const REPO_URL: string = env.VITE_REPO_URL || "";
const assets: string[] = (env.VITE_ASSETS || "BTC_LIVE,BTC_DEMO")
  .split(",")
  .map((s: string) => s.trim())
  .filter(Boolean);
const configured = cfg.rpcUrl !== "" && /^C[A-Z2-7]{55}$/.test(cfg.guardId);
const isTestnet = cfg.passphrase === Networks.TESTNET;
const explorer = isTestnet ? "https://stellar.expert/explorer/testnet" : "https://stellar.expert/explorer/public";

// Known real testnet oracles (public IDs from the providers' docs). Anything else is shown by interface.
const KNOWN: Record<string, string> = {
  CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63: "Reflector",
  CBUF6IADAWPWIDWRTHJNINKXHG2UTIQ6TU2F2HRAXWAI7OT3KJPKK6O4: "Chainlink",
  CA4ANRUJLWRNEY6JT46LP2O7YM2R7HJWYWWIQUPW3WQEYXTV7GHIPC3L: "RedStone",
};
const INTERFACE = [
  { name: "SEP-40", call: "lastprice(asset)", mock: "SEP-40 demo mock" },
  { name: "Chainlink", call: "latest_round(id, 18)", mock: "Chainlink-style demo mock" },
  { name: "RedStone", call: "read_price_and_timestamp()", mock: "RedStone-style demo mock" },
];
const ASSET_LABEL: Record<string, string> = {
  BTC_LIVE: "BTC, real oracles",
  BTC_DEMO: "BTC, demo mocks",
};
const ASSET_NOTE: Record<string, string> = {
  BTC_LIVE:
    "Real testnet feeds from Reflector, Chainlink and RedStone, each read in its own interface. Testnet prices are not market prices.",
  BTC_DEMO:
    "Three demo mock oracles, one per interface, used to show refusals on purpose. They are only refreshed when a demo is recorded, so most of the time the guard refuses them as stale. That is the guard doing its job.",
};

const short = (a: string) => (a.length > 12 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a);
export const sourceName = (r: SourceReading) => KNOWN[r.oracle] ?? INTERFACE[r.kind]?.mock ?? `kind ${r.kind}`;

function age(secs: bigint): string {
  const s = Number(secs);
  if (s < 0) return "in the future";
  if (s < 90) return `${s} s ago`;
  const m = Math.round(s / 60);
  if (m < 90) return `${m} min ago`;
  const h = Math.floor(m / 60);
  if (h < 48) return `${h} h ${m % 60} min ago`;
  return `${Math.floor(h / 24)} days ago`;
}

function duration(secs: number): string {
  if (secs % 3600 === 0) return `${secs / 3600} h`;
  if (secs >= 60) return `${Math.round(secs / 60)} min`;
  return `${secs} s`;
}

const usd = (v: bigint, decimals: number) => {
  const [i, f = ""] = formatPrice(v, decimals).split(".");
  return `$${Number(i).toLocaleString("en-US")}.${(f + "00").slice(0, 2)}`;
};

export function App() {
  const [asset, setAsset] = useState(assets[0] ?? "BTC_LIVE");
  const [rows, setRows] = useState<SourceReading[] | null>(null);
  const [result, setResult] = useState<CheckResult | null>(null);
  const [rules, setRules] = useState<AssetRules | null>(null);
  const [events, setEvents] = useState<RejectedEvent[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [now, setNow] = useState(() => BigInt(Math.floor(Date.now() / 1000)));
  const [readAt, setReadAt] = useState<number | null>(null);

  const refresh = useCallback(async () => {
    if (!configured) return;
    setLoading(true);
    setError(null);
    try {
      const [r, c, cf] = await Promise.all([inspect(cfg, asset), check(cfg, asset), getAsset(cfg, asset)]);
      setRows(r);
      setResult(c);
      setRules(cf);
      setNow(BigInt(Math.floor(Date.now() / 1000)));
      setReadAt(Date.now());
      setEvents(await recentRejections(cfg).catch(() => null));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setRows(null);
      setResult(null);
    } finally {
      setLoading(false);
    }
  }, [asset]);

  useEffect(() => {
    setRows(null);
    setResult(null);
    void refresh();
    const t = setInterval(() => void refresh(), 20_000);
    return () => clearInterval(t);
  }, [refresh]);

  if (!configured) {
    return (
      <main className="page">
        <h1 className="wordmark">Price Guard</h1>
        <p className="lede">
          Set <code>VITE_RPC_URL</code> and <code>VITE_GUARD_ID</code> in <code>web/.env</code> (see{" "}
          <code>web/.env.example</code>). This page only reads. It never asks for a wallet or a key.
        </p>
      </main>
    );
  }

  const decimals = result?.kind === "safe" ? result.decimals : 7;
  const safe = result?.kind === "safe";

  return (
    <main className="page">
      <header className="top">
        <div>
          <h1 className="wordmark">Price Guard</h1>
          <p className="lede">One price from several oracles, or a clear refusal.</p>
        </div>
        <div className="assetSwitch" role="radiogroup" aria-label="Asset">
          {assets.map((a) => (
            <button
              key={a}
              role="radio"
              aria-checked={a === asset}
              className={a === asset ? "on" : ""}
              onClick={() => setAsset(a)}
            >
              {ASSET_LABEL[a] ?? a}
              <span className="assetId">{a}</span>
            </button>
          ))}
        </div>
      </header>

      <p className="context">
        Stellar {isTestnet ? "testnet" : "network"}, read-only. Contract{" "}
        <a href={`${explorer}/contract/${cfg.guardId}`} target="_blank" rel="noreferrer">
          <code title={cfg.guardId}>{short(cfg.guardId)}</code>
        </a>
        .{" "}
        <span className="refresh">
          {loading ? "Reading the chain…" : readAt ? `Read ${Math.max(0, Math.round((Date.now() - readAt) / 1000))} s ago.` : ""}{" "}
          <button className="link" onClick={() => void refresh()} disabled={loading}>
            Read again
          </button>
        </span>
      </p>

      {error && (
        <p className="error">
          Couldn't read the contract: {error}. Check the RPC URL, or try again in a moment.
        </p>
      )}

      <section className={`verdict ${result ? (safe ? "isSafe" : "isRefused") : ""}`} aria-live="polite">
        <div className="verdictHead">
          <div>
            <div className="verdictWord">{result ? (safe ? "Safe price" : "Refused") : "…"}</div>
            {result?.kind === "safe" && <div className="verdictPrice">{usd(result.price, result.decimals)}</div>}
            {result?.kind === "rejected" && (
              <div className="verdictReason">{REASONS[result.reason] ?? `code ${result.reason}`}</div>
            )}
            <div className="verdictDetail">
              {result?.kind === "safe" &&
                `Median of ${result.sourcesUsed} source${result.sourcesUsed === 1 ? "" : "s"}. Oldest reading used: ${age(now - result.timestamp)}.`}
              {result?.kind === "rejected" &&
                `${result.freshSources} fresh source${result.freshSources === 1 ? "" : "s"}, ${result.outliers} outlier${result.outliers === 1 ? "" : "s"}. An app calling price() gets an error instead of a number.`}
            </div>
          </div>
          {rules && (
            <dl className="rules">
              <div>
                <dt>Quorum</dt>
                <dd>
                  {rules.minSources} of {rules.feeds} sources
                </dd>
              </div>
              <div>
                <dt>Max age</dt>
                <dd>{duration(rules.maxAgeSecs)}</dd>
              </div>
              <div>
                <dt>Must agree within</dt>
                <dd>{(rules.maxDeviationBps / 100).toLocaleString("en-US")} %</dd>
              </div>
              <div>
                <dt>One odd source</dt>
                <dd>{rules.dropOutliers ? "dropped" : "refuses all"}</dd>
              </div>
            </dl>
          )}
        </div>
        {rows && rules && <Ruler rows={rows} decimals={decimals} rules={rules} name={sourceName} usd={usd} />}
      </section>

      <p className="note">{ASSET_NOTE[asset] ?? ""}</p>

      <h2>Sources</h2>
      {rows ? (
        <table className="sources">
          <thead>
            <tr>
              <th scope="col">Oracle</th>
              <th scope="col">Interface</th>
              <th scope="col" className="num">
                Price
              </th>
              <th scope="col">Reported</th>
              <th scope="col">Status</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.oracle}>
                <td>
                  <span className={`swatch k${r.kind}`} aria-hidden="true" />
                  {sourceName(r)}
                  <a className="addr" href={`${explorer}/contract/${r.oracle}`} target="_blank" rel="noreferrer">
                    <code title={r.oracle}>{short(r.oracle)}</code>
                  </a>
                </td>
                <td>
                  {INTERFACE[r.kind]?.name ?? r.kind}
                  <code className="call">{INTERFACE[r.kind]?.call}</code>
                </td>
                <td className="num">
                  {r.price === 0n ? "—" : usd(r.price, decimals)}
                  <code className="raw" title="raw value from the oracle">
                    {r.rawPrice === 0n ? "no value" : r.rawPrice.toString()}
                  </code>
                </td>
                <td>{r.timestamp === 0n ? "—" : age(now - r.timestamp)}</td>
                <td>
                  <span className={`status s${r.status}`}>{STATUS[r.status] ?? r.status}</span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="quiet">{loading ? "Reading the sources…" : "No readings yet."}</p>
      )}

      <h2>How a price is decided</h2>
      <ol className="steps">
        <li>
          <b>Read</b> every oracle in its own interface: SEP-40, Chainlink or RedStone.
        </li>
        <li>
          <b>Clean</b>: one decimal scale and seconds. Drop old, future, zero or failing readings.
        </li>
        <li>
          <b>Count</b>: if fewer fresh sources than the quorum are left, refuse.
        </li>
        <li>
          <b>Agree</b>: take the median. A source outside the allowed band is an outlier.
        </li>
      </ol>

      <h2>Refusals written on-chain</h2>
      <p className="quiet small">
        When someone sends <code>check()</code> as a transaction and the guard refuses, it publishes a{" "}
        <code>rejected</code> event. These are the last 24 hours.
      </p>
      {events === null ? (
        <p className="quiet">{loading ? "Reading events…" : "Couldn't read events from this RPC."}</p>
      ) : events.length === 0 ? (
        <p className="quiet">No refusals were sent on-chain in the last 24 hours.</p>
      ) : (
        <ul className="events">
          {events.map((e) => (
            <li key={e.txHash + e.ledger}>
              <time dateTime={e.time}>{new Date(e.time).toUTCString().replace(" GMT", " UTC")}</time>
              <span>{e.asset}</span>
              <span>{REASONS[e.reason] ?? e.reason}</span>
              <a href={`${explorer}/tx/${e.txHash}`} target="_blank" rel="noreferrer">
                transaction <code>{short(e.txHash)}</code>
              </a>
            </li>
          ))}
        </ul>
      )}

      <footer className="foot">
        Prototype. Testnet only, not audited. This page only reads: no wallet,
        no keys.
        {REPO_URL && (
          <>
            {" "}
            <a href={REPO_URL} target="_blank" rel="noreferrer">
              Source code and docs
            </a>
            .
          </>
        )}
      </footer>
    </main>
  );
}
