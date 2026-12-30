import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { parseTs } from './clickhouseView';
import { FLEET_QUERIES, watched, type FleetReading, type PodStat } from './gameFleet';
import type { ClientRecentEvent } from '@kbve/proto/clickhouse-schema';
import { McPlayerListSchema, type McPlayerList } from '@kbve/proto/mc_players-schema';

const TIMEOUT_MS = 10_000;
/** RareIcon reports every 30 s and the Minecraft API every 15; past this a count is old news. */
const STALE_MS = 150_000;

export interface Sample {
	metric: Record<string, string>;
	value: number;
}

export interface FleetDeps {
	vector: (token: string, expr: string) => Promise<Sample[]>;
	mcPlayers: () => Promise<number>;
	chuckrpgPlayers: (token: string) => Promise<number>;
	rareiconPlayers: (token: string) => Promise<number>;
}

async function getJson(url: string): Promise<unknown> {
	const res = await fetch(url, { signal: AbortSignal.timeout(TIMEOUT_MS) });
	if (!res.ok) throw new Error(`HTTP ${res.status}`);
	return res.json();
}

/** No sample means no zone answered Prometheus, which is not the same as nobody playing. */
export function zoneCount(samples: readonly Sample[]): number {
	if (!samples.length) throw new Error('no zone reported');
	return samples.reduce((n, s) => n + s.value, 0);
}

/** The API sends a server that did not answer as one with nobody on it. */
export function mcCount(list: Pick<McPlayerList, 'online' | 'cached_at' | 'servers'>, now: number): number {
	if (!list.servers.length || now - list.cached_at * 1000 >= STALE_MS) throw new Error('no recent report');
	const silent = list.servers.filter((s) => !s.reachable).map((s) => s.server);
	if (silent.length) throw new Error(`${silent.join(', ')} did not answer`);
	return list.online;
}

export function rareiconCount(rows: readonly ClientRecentEvent[], now: number): number {
	const live = rows
		.filter((r) => r.environment === 'production')
		.map((r) => ({ at: parseTs(r.timestamp), extra: r.extra }))
		.filter((r) => now - r.at < STALE_MS)
		.sort((a, b) => b.at - a.at)[0];
	const n = live && (JSON.parse(live.extra) as { players?: unknown }).players;
	if (typeof n !== 'number') throw new Error('no recent report');
	return n;
}

export const liveFleetDeps: FleetDeps = {
	vector: async (token, expr) => (await import('./grafanaService')).promVector(token, expr),
	mcPlayers: async () =>
		mcCount(McPlayerListSchema.parse(await getJson(`${DASH_PROXY_BASE}/api/v1/mc/players`)), Date.now()),
	chuckrpgPlayers: async (token) =>
		zoneCount(await (await import('./grafanaService')).promVector(token, FLEET_QUERIES.chuckrpgPlayers)),
	rareiconPlayers: async (token) =>
		rareiconCount(await (await import('./telemetryService')).fetchRecent(token, 'rareicon', 'tick_time', 1), Date.now()),
};

/** Which processes are ready or running is the answer; every other figure may be missing. */
export async function loadFleet(token: string, deps: FleetDeps = liveFleetDeps): Promise<FleetReading> {
	const soft = <T>(p: Promise<T>) => p.catch(() => null);
	const q = FLEET_QUERIES;
	const [ready, running, recent, started, restarts, memory, cpu, mc, chuckrpg, rareicon] = await Promise.all([
		deps.vector(token, q.ready),
		deps.vector(token, q.running),
		soft(deps.vector(token, q.recent)),
		soft(deps.vector(token, q.started)),
		soft(deps.vector(token, q.restarts)),
		soft(deps.vector(token, q.memory)),
		soft(deps.vector(token, q.cpu)),
		soft(deps.mcPlayers()),
		soft(deps.chuckrpgPlayers(token)),
		soft(deps.rareiconPlayers(token)),
	]);
	if (!ready.length && !(await deps.vector(token, q.any)).length) throw new Error('Prometheus has no pod readings');
	const key = (s: Sample) => `${s.metric['namespace']}/${s.metric['pod']}`;
	const index = (rows: Sample[] | null) => new Map((rows ?? []).map((s) => [key(s), s.value]));
	const [on, at, re, mem, cp] = [running, started, restarts, memory, cpu].map(index);
	const pods: PodStat[] = ready.filter((s) => watched(key(s))).map((s) => ({
		key: key(s),
		ready: s.value === 1,
		running: on.get(key(s)) === 1,
		started: at.get(key(s)) ?? null,
		restarts: re.get(key(s)) ?? null,
		memory: mem.get(key(s)) ?? null,
		cpu: cp.get(key(s)) ?? null,
	}));
	const here = new Set(pods.map((p) => p.key));
	const gone = recent && recent.map(key).filter((k) => watched(k) && !here.has(k));
	return { pods, gone, players: { mc, chuckrpg, rareicon } };
}
