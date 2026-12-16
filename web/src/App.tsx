import { useCallback, useEffect, useState } from "react";
import { Networks } from "@stellar/stellar-sdk";
import {
  check,
  CheckResult,
  Config,
  formatPrice,
  inspect,
  KINDS,
  REASONS,
  recentRejections,
  RejectedEvent,
  SourceReading,
  STATUS,
} from "./guard";

const env = import.meta.env;
// Defaults = the public testnet deployment (README "Testnet deployment"), so the dashboard works with no
// .env at all (local `npm run demo` or a static host such as Vercel). These are public IDs, not secrets.
const TESTNET_GUARD = "CDTXCVJ6PLZ2OIHHXACURBQXH746CQVNNZAL4HVMUYGSARWAMLI62FKT";
const cfg: Config = {
  rpcUrl: env.VITE_RPC_URL || "https://soroban-testnet.stellar.org",
  passphrase: env.VITE_NETWORK_PASSPHRASE || Networks.TESTNET,
  guardId: env.VITE_GUARD_ID || TESTNET_GUARD,
};
const assets: string[] = (env.VITE_ASSETS || "BTC_LIVE,BTC_DEMO")
  .split(",")
  .map((s: string) => s.trim())
  .filter(Boolean);
const configured = cfg.rpcUrl !== "" && /^C[A-Z2-7]{55}$/.test(cfg.guardId);

const short = (a: string) => (a.length > 12 ? `${a.slice(0, 6)}…${a.slice(-4)}` : a);

export function App() {
  const [asset, setAsset] = useState(assets[0] ?? "BTC_LIVE");
  const [rows, setRows] = useState<SourceReading[] | null>(null);
  const [result, setResult] = useState<CheckResult | null>(null);
  const [events, setEvents] = useState<RejectedEvent[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [now, setNow] = useState(() => BigInt(Math.floor(Date.now() / 1000)));

  const refresh = useCallback(async () => {
    if (!configured) return;
    setLoading(true);
    setError(null);
    try {
      const [r, c] = await Promise.all([inspect(cfg, asset), check(cfg, asset)]);
      setRows(r);
      setResult(c);
      setNow(BigInt(Math.floor(Date.now() / 1000)));
      setEvents(await recentRejections(cfg).catch(() => []));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setRows(null);
      setResult(null);
    } finally {
      setLoading(false);
    }
  }, [asset]);

  useEffect(() => {
    void refresh();
    const t = setInterval(() => void refresh(), 15_000);
    return () => clearInterval(t);
  }, [refresh]);

  if (!configured) {
    return (
      <main>
        <h1>Price Guard</h1>
        <p className="note">
          Not configured. Copy <code>web/.env.example</code> to <code>web/.env</code> and set{" "}
          <code>VITE_RPC_URL</code> and <code>VITE_GUARD_ID</code> (the contract ID printed by{" "}
          <code>scripts/deploy.sh</code>). This page is read-only: it never asks for a wallet or a key.
        </p>
      </main>
    );
  }

  const decimals = result?.kind === "safe" ? result.decimals : 7;

  return (
    <main>
      <header>
        <h1>Price Guard</h1>
        <span className="muted">
          contract <code title={cfg.guardId}>{short(cfg.guardId)}</code> · read-only (RPC simulation)
        </span>
      </header>

      <div className="controls">
        <label>
          Asset{" "}
          <select value={asset} onChange={(e) => setAsset(e.target.value)}>
            {assets.map((a) => (
              <option key={a}>{a}</option>
            ))}
          </select>
        </label>
        <button onClick={() => void refresh()} disabled={loading}>
          {loading ? "Reading…" : "Refresh"}
        </button>
      </div>

      <p className="muted">
        {asset === "BTC_LIVE"
          ? "BTC_LIVE reads the real testnet oracles: Reflector (SEP-40), Chainlink and RedStone, each in its own interface. Testnet prices are not market prices."
          : asset === "BTC_DEMO"
            ? "BTC_DEMO uses three demo mock oracles (one per interface) for the refusal demo. They are only refreshed while recording, so if they're older than 1 hour the guard refuses them as Stale. That is the guard working."
            : ""}
      </p>

      {error && <p className="bad">Error: {error}</p>}

      {result && (
        <section className={`verdict ${result.kind}`}>
          {result.kind === "safe" ? (
            <>
              <div className="big">SAFE · {formatPrice(result.price, result.decimals)}</div>
              <div>
                median of {result.sourcesUsed} source{result.sourcesUsed === 1 ? "" : "s"} · oldest
                reading {String(now - result.timestamp)} s ago
              </div>
            </>
          ) : (
            <>
              <div className="big">REJECTED · {REASONS[result.reason] ?? `code ${result.reason}`}</div>
              <div>
                {result.freshSources} fresh source(s), {result.outliers} outlier(s)
              </div>
            </>
          )}
        </section>
      )}

      {rows && (
        <table>
          <thead>
            <tr>
              <th>Oracle</th>
              <th>Interface</th>
              <th>Status</th>
              <th>Raw</th>
              <th>Normalised</th>
              <th>Age</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.oracle}>
                <td>
                  <code title={r.oracle}>{short(r.oracle)}</code>
                </td>
                <td>{KINDS[r.kind] ?? r.kind}</td>
                <td className={r.status === 0 ? "ok" : "bad"}>{STATUS[r.status] ?? r.status}</td>
                <td>{r.rawPrice === 0n ? "—" : r.rawPrice.toString()}</td>
                <td>{r.price === 0n ? "—" : formatPrice(r.price, decimals)}</td>
                <td>{r.timestamp === 0n ? "—" : `${String(now - r.timestamp)} s`}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <h2>Recent on-chain refusals</h2>
      {events.length === 0 ? (
        <p className="muted">None in the RPC's recent window.</p>
      ) : (
        <ul className="events">
          {events.map((e) => (
            <li key={e.txHash + e.ledger}>
              {e.time} · {e.asset} · {REASONS[e.reason] ?? e.reason} · ledger {e.ledger} ·{" "}
              <a href={`https://stellar.expert/explorer/testnet/tx/${e.txHash}`} target="_blank" rel="noreferrer">
                <code>{short(e.txHash)}</code>
              </a>
            </li>
          ))}
        </ul>
      )}
    </main>
  );
}
