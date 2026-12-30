import { esc } from './html';

export type { McPlayerList as RawMcPlayerList } from '@kbve/proto/mc_players-schema';
import type { McPlayerList as RawMcPlayerList } from '@kbve/proto/mc_players-schema';

export interface McPlayer {
	name: string;
	uuid: string | null;
}

export interface McServer {
	name: string;
	online: number;
	max: number;
	reachable: boolean;
	players: McPlayer[];
}

export const MC_SERVER_ORDER = ['velocity', 'lobby', 'survival'];

const META: Record<string, { label: string; role: string }> = {
	velocity: { label: 'Velocity proxy', role: 'The network edge players connect to; it routes them to a backend.' },
	lobby: { label: 'Lobby', role: 'The spawn world every player lands in first.' },
	survival: { label: 'Survival', role: 'The main play world, on Fabric.' },
};

export function serverMeta(server: string): { label: string; role: string } {
	return META[server] ?? { label: server, role: '' };
}

export function mapPlayerList(raw: RawMcPlayerList): McServer[] {
	const rank = (s: string) => {
		const i = MC_SERVER_ORDER.indexOf(s);
		return i === -1 ? MC_SERVER_ORDER.length : i;
	};
	return (raw.servers ?? [])
		.map((s) => ({
			name: s.server,
			online: s.online,
			max: s.max,
			reachable: s.reachable,
			players: (raw.players ?? [])
				.filter((p) => p.server === s.server)
				.map((p) => ({ name: p.name, uuid: p.uuid })),
		}))
		.sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name));
}

export function ago(seconds: number): string {
	if (!Number.isFinite(seconds)) return '…';
	const s = Math.max(0, Math.round(seconds));
	if (s < 60) return `${s}s ago`;
	const m = Math.round(s / 60);
	return m < 60 ? `${m}m ago` : `${Math.round(m / 60)}h ago`;
}

export interface Stat {
	value: string;
	note: string;
	tone?: 'ok' | 'warn' | 'crit' | 'info';
}

export type StatKey = 'players' | 'slots' | 'up' | 'age';

const silent = (raw: RawMcPlayerList) => (raw.servers ?? []).filter((s) => !s.reachable).map((s) => serverMeta(s.server).label);

// Velocity, when it reports, counts every player its backends hold, so the
// API's own total is used rather than a sum of servers.
export function stats(raw: RawMcPlayerList, nowS: number): Record<StatKey, Stat> {
	const servers = raw.servers ?? [];
	const up = servers.filter((s) => s.reachable).length;
	const age = nowS - raw.cached_at;
	const none = up ? null : { value: '—', note: 'No server answered' };
	const partial = up < servers.length ? `Not counting ${silent(raw).join(', ')}` : '';
	return {
		players: none ?? {
			value: String(raw.online),
			note: partial || (raw.online ? 'Across the network' : 'Nobody is on'),
			tone: raw.online ? 'ok' : undefined,
		},
		slots: none ?? { value: String(raw.max), note: partial || `${Math.max(0, raw.max - raw.online)} free` },
		up: {
			value: `${up} of ${servers.length}`,
			note: up === servers.length ? 'All answering RCON' : `${servers.length - up} not answering`,
			tone: !servers.length ? 'info' : up === servers.length ? 'ok' : up ? 'warn' : 'crit',
		},
		age: {
			value: ago(age),
			note: 'Re-read over RCON every 15 s',
			// Two missed refreshes means the poller itself has stopped.
			tone: age > 45 ? 'warn' : undefined,
		},
	};
}

export interface Aside {
	tone: 'ok' | 'warn' | 'crit';
	label: string;
	title: string;
	text: string;
}

export function aside(raw: RawMcPlayerList): Aside {
	const servers = raw.servers ?? [];
	const down = silent(raw);
	const names = (raw.players ?? []).map((p) => p.name);
	const who = names.length
		? `${names.slice(0, 5).join(', ')}${names.length > 5 ? ` and ${names.length - 5} more` : ''}.`
		: down.length
			? ''
			: 'Nobody is playing right now.';
	if (!servers.length)
		return { tone: 'crit', label: 'No servers', title: 'No server answered', text: 'The player list came back empty; RCON may be unset on the API.' };
	if (down.length === servers.length)
		return { tone: 'crit', label: 'Down', title: 'Every server is unreachable', text: `${down.join(', ')} did not answer RCON.` };
	return {
		tone: down.length ? 'warn' : 'ok',
		label: down.length ? 'Partly up' : 'Up',
		title: `${raw.online} ${raw.online === 1 ? 'player' : 'players'} ${down.length ? 'on the servers that answered' : 'online'}`,
		text: down.length ? `${down.join(', ')} not answering. ${who}`.trim() : `${who} mc.kbve.com`,
	};
}

export function serverHtml(s: McServer): string {
	const meta = serverMeta(s.name);
	const players =
		s.name === 'velocity'
			? ''
			: s.players.length
				? `<ul class="gs-chips" aria-label="Players on ${esc(meta.label)}">${s.players.map((p) => `<li class="gs-chip">${esc(p.name)}</li>`).join('')}</ul>`
				: '<p class="gs-server__none">No players.</p>';
	const body = s.reachable
		? `<p class="gs-server__count"><span class="gs-server__n">${s.online}</span> of ${s.max} slots</p>${players}`
		: '<p class="gs-server__none">Players unknown: it did not answer the last check.</p>';
	return `<li class="bento-cell bento-card gs-server" data-server="${esc(s.name)}"><div class="gs-server__head"><h3 class="gs-server__title"><span class="gs-dot" data-tone="${s.reachable ? 'ok' : 'crit'}" aria-hidden="true"></span>${esc(meta.label)}</h3><span class="bd-pill" data-tone="${s.reachable ? 'ok' : 'crit'}">${s.reachable ? 'Online' : 'Unreachable'}</span></div>${meta.role ? `<p class="gs-server__role">${esc(meta.role)}</p>` : ''}${body}</li>`;
}

// The edge function's RCON map: velocity has no RCON there.
export const CONSOLE_SERVERS = ['lobby', 'survival'] as const;
export type ConsoleServer = (typeof CONSOLE_SERVERS)[number];
export type Action = 'broadcast' | 'teleport';

export const ACTIONS: { id: Action; label: string; hint: string }[] = [
	{ id: 'broadcast', label: 'Broadcast', hint: 'Says a line in chat to everyone on the chosen server.' },
	{ id: 'teleport', label: 'Teleport', hint: 'Moves a player to another player, or to x y z.' },
];

const NAME = /^[A-Za-z0-9_]{3,16}$/;
const MAX_MESSAGE = 256;

export type Built = { ok: true; body: Record<string, unknown>; summary: string } | { ok: false; error: string };

// Checks the same rules the edge function does, so a typo is caught here
// rather than spent on a round-trip that answers 400.
export function buildRequest(
	action: Action,
	server: string,
	fields: { message?: string; player?: string; target?: string },
): Built {
	if (!(CONSOLE_SERVERS as readonly string[]).includes(server)) return { ok: false, error: 'Pick lobby or survival.' };
	if (action === 'broadcast') {
		const message = (fields.message ?? '').trim();
		if (!message) return { ok: false, error: 'Write the message first.' };
		if (message.length > MAX_MESSAGE) return { ok: false, error: `Keep it under ${MAX_MESSAGE} characters.` };
		return { ok: true, body: { command: 'admin.broadcast', server, message }, summary: `say ${message}` };
	}
	const player = (fields.player ?? '').trim();
	if (!NAME.test(player)) return { ok: false, error: 'Player must be a Minecraft name: 3 to 16 letters, digits or _.' };
	const target = (fields.target ?? '').trim();
	if (NAME.test(target))
		return { ok: true, body: { command: 'admin.teleport', server, player, target_player: target }, summary: `tp ${player} ${target}` };
	const xyz = target.split(/[\s,]+/).filter(Boolean).map(Number);
	if (xyz.length === 3 && xyz.every(Number.isFinite)) {
		const [x, y, z] = xyz;
		return { ok: true, body: { command: 'admin.teleport', server, player, x, y, z }, summary: `tp ${player} ${x} ${y} ${z}` };
	}
	return { ok: false, error: 'Target must be a player name or three numbers: x y z.' };
}

export interface LogEntry {
	id: number;
	ts: number;
	server: string;
	summary: string;
	ok: boolean;
	output: string;
	ms: number;
}

export function appendLog(log: readonly LogEntry[], entry: Omit<LogEntry, 'id'>): LogEntry[] {
	const id = (log[0]?.id ?? 0) + 1;
	return [{ ...entry, id }, ...log].slice(0, 50);
}

// The proxy refuses with {error, message}; the function with {error}.
export function readResult(status: number, body: unknown): { ok: boolean; output: string } {
	const b = (body && typeof body === 'object' ? body : {}) as Record<string, unknown>;
	const str = (k: string) => (typeof b[k] === 'string' ? (b[k] as string) : '');
	if (status >= 200 && status < 300 && b['success'] === true) return { ok: true, output: str('response') || '(no output)' };
	if (status === 401) return { ok: false, output: 'Your session was refused; sign in again.' };
	if (status === 403 && str('message')) return { ok: false, output: str('message') };
	return { ok: false, output: str('error') || str('message') || `HTTP ${status}` };
}

export function logHtml(e: LogEntry): string {
	const when = new Date(e.ts).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
	return `<li class="gs-log" data-ok="${e.ok}"><div class="gs-log__head"><code class="gs-log__cmd">${esc(e.summary)}</code><span class="bd-pill" data-tone="${e.ok ? 'ok' : 'crit'}">${e.ok ? `${e.ms} ms` : 'Failed'}</span></div><p class="gs-log__meta">${esc(`${serverMeta(e.server).label}, ${when}`)}</p><pre class="gs-log__out">${esc(e.output)}</pre></li>`;
}
