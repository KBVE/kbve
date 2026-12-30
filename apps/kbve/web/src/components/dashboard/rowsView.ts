import { esc } from './html';

// Mirrors CHUCKRPG_TENANTS in kube/kbve/manifests/dashboard-proxy-deployment.yaml;
// the proxy has no route that lists them.
export const TENANTS = [{ id: 'chuckrpg-beta', label: 'Beta' }] as const;
export type TenantId = (typeof TENANTS)[number]['id'];

export const DASH = '…';

export type ServerState = 'Allocated' | 'Ready' | 'Scheduled' | 'Shutdown' | 'Unknown';
export type ServerFilter = 'all' | 'allocated' | 'ready' | 'shutdown';
export type Tone = 'ok' | 'warn' | 'crit' | 'info';

export const FILTERS: readonly (readonly [ServerFilter, string])[] = [
	['all', 'All'],
	['allocated', 'Allocated'],
	['ready', 'Ready'],
	['shutdown', 'Shutdown'],
];

export interface RawGameServer {
	name?: string;
	state?: string;
	address?: string;
	port?: number;
	age_seconds?: number;
	// The rn adapter read these; ROWS's GameServerInfo does not send them yet.
	zone_instance_id?: number | null;
	map_name?: string;
	players?: number;
}

export interface RawFleet {
	fleet_name?: string;
	namespace?: string;
	ready?: number;
	allocated?: number;
	shutdown?: number;
	scheduled?: number;
	game_servers?: RawGameServer[];
	error?: string;
}

export interface RawCheck {
	ok?: boolean;
	latency_ms?: number;
	error?: string | null;
	circuit_breaker?: { state?: string; consecutive_failures?: number } | null;
}

export interface RawHealth {
	status?: string;
	version?: string;
	uptime_seconds?: number;
	checks?: Record<string, RawCheck>;
	active_sessions?: number;
	active_instances?: number;
	spinup_locks?: number;
}

export interface Player {
	character_name: string;
	user_session_guid?: string;
	zone_name: string | null;
	zone_instance_id: number | null;
}

export interface RawPlayers {
	total?: number;
	players?: Player[];
}

export interface InstanceEvent {
	timestamp: string;
	event: string;
	zone_instance_id: number;
	map_name: string;
	game_server: string;
	trigger: string;
}

export interface Server {
	name: string;
	state: ServerState;
	address: string;
	port: number;
	ageSeconds: number;
	zoneInstanceId: number | null;
	mapName: string;
	players: number;
}

export interface Fleet {
	name: string;
	servers: Server[];
	error: string | null;
}

export function normalizeState(state: string | undefined): ServerState {
	const s = (state ?? '').toLowerCase();
	if (s.includes('allocated')) return 'Allocated';
	if (s.includes('ready')) return 'Ready';
	if (s.includes('shutdown')) return 'Shutdown';
	if (s.includes('scheduled') || s.includes('starting') || s.includes('creating'))
		return 'Scheduled';
	return 'Unknown';
}

const ORDER: Record<ServerState, number> = {
	Allocated: 0,
	Ready: 1,
	Scheduled: 2,
	Shutdown: 3,
	Unknown: 4,
};

// Busy servers first, then the oldest within each state: the one most likely
// to need a look sits at the top.
export function toFleet(raw: RawFleet | null | undefined): Fleet {
	const servers = (raw?.game_servers ?? [])
		.map(
			(g): Server => ({
				name: g.name ?? '',
				state: normalizeState(g.state),
				address: g.address ?? '',
				port: g.port ?? 0,
				ageSeconds: g.age_seconds ?? 0,
				zoneInstanceId: g.zone_instance_id ?? null,
				mapName: g.map_name ?? '',
				players: g.players ?? 0,
			}),
		)
		.sort((a, b) => ORDER[a.state] - ORDER[b.state] || b.ageSeconds - a.ageSeconds);
	return { name: raw?.fleet_name ?? '', servers, error: raw?.error ?? null };
}

export function serverCounts(servers: readonly Server[]): Record<ServerFilter, number> {
	const n = (s: ServerState) => servers.filter((x) => x.state === s).length;
	return {
		all: servers.length,
		allocated: n('Allocated'),
		ready: n('Ready'),
		shutdown: n('Shutdown'),
	};
}

export function filterServers(servers: readonly Server[], f: ServerFilter): Server[] {
	return f === 'all' ? [...servers] : servers.filter((s) => s.state.toLowerCase() === f);
}

export function age(seconds: number): string {
	if (!Number.isFinite(seconds) || seconds < 60) return 'under a minute';
	const m = Math.floor(seconds / 60);
	if (m < 60) return `${m}m`;
	const h = Math.floor(m / 60);
	if (h < 48) return `${h}h ${m % 60}m`;
	return `${Math.floor(h / 24)}d ${h % 24}h`;
}

export const stateTone = (s: ServerState): Tone =>
	s === 'Allocated' ? 'ok' : s === 'Scheduled' ? 'warn' : 'info';

export interface Stats {
	servers: string;
	allocated: string;
	ready: string;
	players: string;
	serversNote: string;
	allocatedNote: string;
	readyNote: string;
	playersNote: string;
}

export function stats(fleet: Fleet | null, players: RawPlayers | null): Stats {
	const c = fleet ? serverCounts(fleet.servers) : null;
	const list = players?.players ?? [];
	const total = players ? (players.total ?? list.length) : null;
	const zones = new Set(list.map((p) => p.zone_instance_id).filter((z) => z !== null)).size;
	const scheduled = fleet ? fleet.servers.filter((s) => s.state === 'Scheduled').length : 0;
	return {
		servers: c ? String(c.all) : DASH,
		allocated: c ? String(c.allocated) : DASH,
		ready: c ? String(c.ready) : DASH,
		players: total === null ? DASH : String(total),
		serversNote: !fleet
			? 'In the Agones fleet'
			: fleet.error
				? 'Fleet did not answer'
				: scheduled
					? `${scheduled} starting up`
					: fleet.name
						? `Fleet ${fleet.name}`
						: 'In the Agones fleet',
		allocatedNote: 'Hosting a zone',
		readyNote: 'Warm, waiting for a zone',
		playersNote:
			total === null
				? 'Characters in the world'
				: total === 0
					? 'Nobody in the world'
					: `Across ${zones} zone${zones === 1 ? '' : 's'}`,
	};
}

export function healthTone(status: string | undefined): Tone {
	if (status === 'healthy') return 'ok';
	if (status === 'degraded') return 'warn';
	if (status === 'unhealthy') return 'crit';
	return 'info';
}

const CHECK_NAMES: Record<string, string> = {
	postgres: 'Postgres',
	rabbitmq: 'RabbitMQ',
	agones: 'Agones',
};

function checkNote(name: string, c: RawCheck): string {
	if (!c.ok) return c.error || 'Down';
	if (typeof c.latency_ms === 'number') return `${c.latency_ms} ms`;
	const cb = c.circuit_breaker;
	if (name === 'agones' && cb?.state && cb.state !== 'closed') return `Circuit ${cb.state}`;
	return 'Up';
}

export function healthHtml(h: RawHealth): string {
	const status = h.status ?? 'unknown';
	const checks = Object.entries(h.checks ?? {})
		.map(
			([k, c]) =>
				`<li class="rw-check" data-tone="${c.ok ? 'ok' : 'crit'}"><span class="rw-dot" aria-hidden="true"></span><span class="rw-check__name">${esc(CHECK_NAMES[k] ?? k)}</span><span class="rw-check__note">${esc(checkNote(k, c))}</span></li>`,
		)
		.join('');
	const facts = [
		h.version ? `Version ${h.version}` : '',
		typeof h.uptime_seconds === 'number' ? `up ${age(h.uptime_seconds)}` : '',
		typeof h.active_sessions === 'number'
			? `${h.active_sessions} session${h.active_sessions === 1 ? '' : 's'}`
			: '',
	]
		.filter(Boolean)
		.join(' · ');
	return `<div class="rw-status"><span class="bd-pill" data-tone="${healthTone(status)}">${esc(status.charAt(0).toUpperCase() + status.slice(1))}</span><span class="rw-status__facts">${esc(facts)}</span></div><ul class="rw-checks">${checks}</ul>`;
}

export function serverRowHtml(s: Server): string {
	const where = s.address ? `${s.address}:${s.port}` : 'No address yet';
	const zone = s.mapName
		? `${s.mapName}${s.zoneInstanceId !== null ? `, instance ${s.zoneInstanceId}` : ''}`
		: s.zoneInstanceId !== null
			? `Instance ${s.zoneInstanceId}`
			: '';
	const players =
		s.players > 0
			? `<span class="bd-pill" data-tone="ok">${s.players} player${s.players === 1 ? '' : 's'}</span>`
			: '';
	return `<li class="rw-row" data-tone="${stateTone(s.state)}"><span class="rw-dot" aria-hidden="true"></span><div class="rw-row__main"><span class="rw-row__title">${esc(s.name)}</span><span class="rw-row__meta">${esc([zone, where].filter(Boolean).join(' · '))}</span></div><span class="rw-row__pills"><span class="bd-pill" data-tone="${stateTone(s.state)}">${esc(s.state)}</span>${players}</span><span class="rw-row__when">${esc(age(s.ageSeconds))}</span></li>`;
}

export function playerRowHtml(p: Player): string {
	const zone = p.zone_name ?? 'Unknown zone';
	const inst = p.zone_instance_id !== null ? `instance ${p.zone_instance_id}` : '';
	return `<li class="rw-row rw-row--compact"><div class="rw-row__main"><span class="rw-row__title">${esc(p.character_name)}</span><span class="rw-row__meta">${esc([zone, inst].filter(Boolean).join(', '))}</span></div></li>`;
}

const EVENT_TONE: Record<string, Tone> = {
	allocate: 'ok',
	deallocate: 'info',
	restart: 'warn',
};

export const eventTone = (e: string): Tone =>
	EVENT_TONE[e] ?? (e.includes('fail') ? 'crit' : 'info');

const clock = (iso: string) => {
	const t = Date.parse(iso);
	return Number.isFinite(t)
		? new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
		: '';
};

export function eventRowHtml(e: InstanceEvent): string {
	const label = e.event.replace(/_/g, ' ');
	const meta = [
		e.map_name ? `${e.map_name}, instance ${e.zone_instance_id}` : `Instance ${e.zone_instance_id}`,
		e.game_server,
		e.trigger ? `by ${e.trigger}` : '',
	]
		.filter(Boolean)
		.join(' · ');
	return `<li class="rw-row rw-row--compact"><div class="rw-row__main"><span class="rw-row__event"><span class="bd-pill" data-tone="${eventTone(e.event)}">${esc(label)}</span></span><span class="rw-row__meta">${esc(meta)}</span></div><time class="rw-row__when" datetime="${esc(e.timestamp)}">${esc(clock(e.timestamp))}</time></li>`;
}
