import type { Coverage } from '@kbve/dash';
import { esc } from './html';
import { age } from './rowsView';
import { formatBytesBin } from './storageView';

export type PlayerSource = 'mc' | 'chuckrpg' | 'rareicon';
export type GameState = 'up' | 'partial' | 'down';
export type Tone = 'ok' | 'warn' | 'crit';

interface Part {
	label: string;
	/** Matched against `namespace/pod`. */
	pod: RegExp;
}

export interface GameDef {
	id: string;
	name: string;
	parts: readonly Part[];
	players?: PlayerSource;
	link?: { href: string; label: string };
}

export const GAMES: readonly GameDef[] = [
	{
		id: 'minecraft',
		name: 'Minecraft',
		parts: [
			{ label: 'Velocity', pod: /^arc-runners\/mc-velocity-/ },
			{ label: 'Lobby', pod: /^arc-runners\/mc-lobby-/ },
			{ label: 'Survival', pod: /^arc-runners\/mc-fabric-/ },
		],
		players: 'mc',
		link: { href: '/dashboard/gameops/mc/', label: 'Console' },
	},
	{
		id: 'chuckrpg',
		name: 'ChuckRPG',
		parts: [
			{ label: 'Game server', pod: /^chuckrpg\/psx-/ },
			{ label: 'ROWS', pod: /^rows-chuckrpg-beta\/rows-/ },
		],
		players: 'chuckrpg',
		link: { href: '/dashboard/gameops/rows/', label: 'Console' },
	},
	{
		id: 'rareicon',
		name: 'RareIcon',
		parts: [{ label: 'World server', pod: /^rareicon\/rareicon-server-/ }],
		players: 'rareicon',
		link: { href: '/project/rareicon-server/', label: 'Project' },
	},
	{
		id: 'arpg',
		name: 'ARPG',
		parts: [{ label: 'World server', pod: /^arpg\/arpg-server-/ }],
		link: { href: '/project/arpg-server/', label: 'Project' },
	},
];

const SEL =
	'namespace=~"arc-runners|chuckrpg|rows-chuckrpg-beta|rareicon|arpg",pod=~"(mc|psx|rows|rareicon-server|arpg-server)-.+"';

/** SEL is wider than the games: `arc-runners/rows-` is also a retired fleet's. */
export const watched = (key: string) => GAMES.some((g) => g.parts.some((p) => p.pod.test(key)));

export const FLEET_QUERIES = {
	/** No answer here means Prometheus has no pod data, not that every game is gone. */
	any: 'count(kube_pod_status_ready{condition="true"})',
	ready: `max by (namespace, pod) (kube_pod_status_ready{condition="true",${SEL}})`,
	running: `min by (namespace, pod) (kube_pod_container_status_running{${SEL}})`,
	recent: `max by (namespace, pod) (last_over_time(kube_pod_start_time{${SEL}}[24h]))`,
	started: `max by (namespace, pod) (kube_pod_start_time{${SEL}})`,
	restarts: `sum by (namespace, pod) (increase(kube_pod_container_status_restarts_total{${SEL}}[24h]))`,
	memory: `sum by (namespace, pod) (container_memory_working_set_bytes{container!="",${SEL}})`,
	cpu: `sum by (namespace, pod) (rate(container_cpu_usage_seconds_total{container!="",${SEL}}[5m]))`,
	chuckrpgPlayers: 'sum(psx_zone_players{namespace="chuckrpg"})',
} as const;

export interface PodStat {
	/** `namespace/pod`. */
	key: string;
	ready: boolean;
	running: boolean;
	started: number | null;
	restarts: number | null;
	memory: number | null;
	cpu: number | null;
}

export interface FleetReading {
	pods: PodStat[];
	/** `namespace/pod` of each pod of the last day that is no longer there; null if not known. */
	gone: string[] | null;
	/** Null where the game's own API did not answer. */
	players: Record<PlayerSource, number | null>;
}

export interface Game {
	def: GameDef;
	state: GameState;
	down: string[];
	upSeconds: number | null;
	restarts: number | null;
	restartsRead: Coverage;
	/** Pods replaced in the last day; a new pod counts its restarts from zero. */
	replaced: number | null;
	memory: number | null;
	cpu: number | null;
	players: number | null;
}

const total = (pods: readonly PodStat[], of: (p: PodStat) => number | null) => {
	const known = pods.map(of).filter((n) => n !== null);
	return known.length ? known.reduce((a, b) => a + b, 0) : null;
};

export function shapeGames(r: FleetReading, now: number): Game[] {
	return GAMES.map((def) => {
		const byPart = def.parts.map((part) => {
			const pods = r.pods.filter((x) => part.pod.test(x.key));
			return { label: part.label, pods, up: pods.filter((p) => p.ready) };
		});
		const pods = byPart.flatMap((p) => p.pods);
		const down = byPart.filter((p) => !p.up.length).map((p) => p.label);
		const starts = byPart
			.flatMap((p) => p.up)
			.map((p) => p.started)
			.filter((n) => n !== null);
		return {
			def,
			state: !down.length ? 'up' : down.length === def.parts.length ? 'down' : 'partial',
			down,
			upSeconds: starts.length ? now / 1000 - Math.max(...starts) : null,
			restarts: total(pods, (p) => p.restarts),
			restartsRead: { read: pods.filter((p) => p.restarts !== null).length, of: pods.length },
			replaced: r.gone && r.gone.filter((key) => def.parts.some((p) => p.pod.test(key))).length,
			memory: total(pods, (p) => p.memory),
			cpu: total(pods, (p) => p.cpu),
			players: def.players ? r.players[def.players] : null,
		};
	});
}

export interface FleetSummary {
	up: number;
	games: number;
	players: number | null;
	/** The games whose player count is in `players`. */
	counted: string[];
	playersRead: Coverage;
	restarts: number | null;
	restartsRead: Coverage;
	/** Games with a pod replaced in the last day; null if not known. */
	replaced: { name: string; pods: number }[] | null;
	memory: number | null;
	/** Games with a process down, worst first. */
	troubled: { name: string; state: GameState; down: string[] }[];
}

const sum = (games: readonly Game[], of: (g: Game) => number | null) => {
	const known = games.map(of).filter((n) => n !== null);
	return known.length ? known.reduce((a, b) => a + b, 0) : null;
};

export function summarize(games: readonly Game[]): FleetSummary {
	const rank: Record<GameState, number> = { down: 0, partial: 1, up: 2 };
	return {
		up: games.filter((g) => g.state === 'up').length,
		games: games.length,
		players: sum(games, (g) => g.players),
		counted: games.filter((g) => g.players !== null).map((g) => g.def.name),
		playersRead: {
			read: games.filter((g) => g.players !== null).length,
			of: games.filter((g) => g.def.players).length,
		},
		restartsRead: {
			read: games.reduce((n, g) => n + g.restartsRead.read, 0),
			of: games.reduce((n, g) => n + g.restartsRead.of, 0),
		},
		restarts: sum(games, (g) => (g.restarts === null ? null : Math.round(g.restarts))),
		replaced: games.some((g) => g.replaced === null)
			? null
			: games.filter((g) => g.replaced).map((g) => ({ name: g.def.name, pods: g.replaced ?? 0 })),
		memory: sum(games, (g) => g.memory),
		troubled: games
			.filter((g) => g.state !== 'up')
			.sort((a, b) => rank[a.state] - rank[b.state])
			.map((g) => ({ name: g.def.name, state: g.state, down: g.down })),
	};
}

const list = (names: readonly string[]) => new Intl.ListFormat('en-GB').format(names);

export const DASH = '—';
const num = (n: number | null) => (n === null ? DASH : String(Math.round(n)));

export const STATS = [
	{ id: 'up', label: 'Games up' },
	{ id: 'players', label: 'Players online' },
	{ id: 'restarts', label: 'Restarts, last day' },
	{ id: 'memory', label: 'Memory in use' },
] as const;
export type StatId = (typeof STATS)[number]['id'];

function restartNote(s: FleetSummary): string {
	if (s.replaced?.length)
		return s.replaced.map((r) => `${r.name}: ${r.pods} ${r.pods === 1 ? 'pod' : 'pods'} replaced`).join(', ');
	if (s.restarts === null) return 'Could not be read';
	const { read, of } = s.restartsRead;
	if (read < of) return `Read for ${read} of ${of} pods`;
	if (s.restarts) return 'A process went down and came back';
	return s.replaced ? 'None' : 'None in the pods running now';
}

export function statValues(
	s: FleetSummary | null,
	unknown = false,
): Record<StatId, { value: string; note: string; tone?: Tone }> {
	if (!s) {
		const none = unknown ? { value: DASH, note: 'Could not be read' } : { value: '…', note: '' };
		return { up: none, players: none, restarts: none, memory: none };
	}
	return {
		up: {
			value: `${s.up} of ${s.games}`,
			note: s.troubled.length ? `${s.troubled.map((t) => t.name).join(', ')} not fully up` : 'Every process is up',
			tone: s.up === s.games ? 'ok' : s.up ? 'warn' : 'crit',
		},
		players: {
			value: num(s.players),
			note: s.players === null ? 'No game reported' : `In ${list(s.counted)}`,
		},
		restarts: {
			value: num(s.restarts),
			note: restartNote(s),
			tone: s.restarts ? 'warn' : undefined,
		},
		memory: { value: s.memory === null ? DASH : formatBytesBin(s.memory), note: 'Across every game process' },
	};
}

export function verdict(s: FleetSummary): { tone: Tone; label: string; title: string; text: string } {
	const troubles = s.troubled.map((t) => (t.state === 'down' ? `${t.name} is down` : `${t.name}: ${t.down.join(', ')} down`)).join('. ');
	if (!s.troubled.length)
		return {
			tone: 'ok',
			label: 'All up',
			title: `All ${s.games} games are up`,
			text:
				s.players === null
					? ''
					: `${s.players || 'No'} ${s.players === 1 ? 'player' : 'players'} in ${list(s.counted)}.`,
		};
	return {
		tone: s.up ? 'warn' : 'crit',
		label: s.up ? 'Needs a look' : 'All down',
		title: `${s.up} of ${s.games} games are up`,
		text: `${troubles}.`,
	};
}

const STATE: Record<GameState, { label: string; tone: Tone }> = {
	up: { label: 'Up', tone: 'ok' },
	partial: { label: 'Partly up', tone: 'warn' },
	down: { label: 'Down', tone: 'crit' },
};

/** One row per game; `g` is null until the first answer, so the frame is fixed. */
export function rowHtml(def: GameDef, g: Game | null, unknown = false): string {
	const cell = (label: string, value: string) =>
		`<td class="go-num" data-label="${label}">${esc(value)}</td>`;
	const state = g
		? `<span class="bd-pill" data-tone="${STATE[g.state].tone}">${STATE[g.state].label}</span>`
		: `<span class="bd-pill">${unknown ? 'Unknown' : '…'}</span>`;
	const parts = def.parts
		.map((p) =>
			g?.down.includes(p.label)
				? `<span class="go-part" data-tone="crit">${esc(p.label)} down</span>`
				: `<span class="go-part">${esc(p.label)}</span>`,
		)
		.join('');
	const link = def.link
		? `<a class="bd-btn" href="${esc(def.link.href)}" aria-label="${esc(`${def.name} ${def.link.label.toLowerCase()}`)}">${esc(def.link.label)}</a>`
		: '';
	const wait = g || unknown ? DASH : '…';
	return `<tr><th scope="row" class="go-game"><span class="go-game__name">${esc(def.name)}</span><span class="go-parts">${parts}</span></th><td data-label="State">${state}</td>${cell('Players', def.players ? (g ? num(g.players) : wait) : DASH)}${cell('Up for', g && g.upSeconds !== null ? age(g.upSeconds) : wait)}${cell('Restarts', g ? `${num(g.restarts)}${g.replaced ? `, ${g.replaced} replaced` : ''}` : wait)}${cell('CPU cores', g && g.cpu !== null ? g.cpu.toFixed(2) : wait)}${cell('Memory', g && g.memory !== null ? formatBytesBin(g.memory) : wait)}<td class="go-link">${link}</td></tr>`;
}

export const rowsHtml = (games: readonly Game[] | null, unknown = false): string =>
	GAMES.map((d, i) => rowHtml(d, games?.[i] ?? null, unknown)).join('');
