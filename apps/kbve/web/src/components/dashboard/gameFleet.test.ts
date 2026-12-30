import { describe, expect, it } from 'vitest';
import { FLEET_QUERIES, GAMES, rowsHtml, shapeGames, statValues, summarize, verdict, type PodStat } from './gameFleet';
import { loadFleet, mcCount, rareiconCount, zoneCount, type Sample } from './gameFleetService';

const NOW = Date.parse('2026-11-24T06:00:00Z');
const pod = (key: string, over: Partial<PodStat> = {}): PodStat => ({
	key,
	ready: true,
	running: true,
	started: NOW / 1000 - 3600,
	restarts: 0,
	memory: 1024,
	cpu: 0.5,
	...over,
});
const game = (id: string, pods: PodStat[]) =>
	shapeGames({ pods, gone: [], players: { mc: 3, chuckrpg: null, rareicon: null } }, NOW).find((g) => g.def.id === id)!;

describe('shapeGames', () => {
	it('matches no pod to two games, nor a game server to its backend', () => {
		for (const key of ['chuckrpg/psx-6559454bfb-mp4x4', 'rows-chuckrpg-beta/rows-a', 'arc-runners/mc-fabric-a'])
			expect(GAMES.flatMap((g) => g.parts).filter((p) => p.pod.test(key)), key).toHaveLength(1);
	});

	it('is up while a replacement starts beside a ready pod', () => {
		const g = game('rareicon', [pod('rareicon/rareicon-server-a'), pod('rareicon/rareicon-server-b', { ready: false, started: NOW / 1000 })]);
		expect(g.state).toBe('up');
		expect(g.upSeconds).toBe(3600);
	});

	it('is down with no pod at all, and reports no figures it does not have', () => {
		const g = game('rareicon', []);
		expect(g.state).toBe('down');
		expect([g.upSeconds, g.memory, g.cpu, g.restarts, g.players]).toEqual([null, null, null, null, null]);
	});

	it('takes players only from games that report them', () => {
		expect(game('minecraft', []).players).toBe(3);
		expect(game('chuckrpg', []).players).toBeNull();
		expect(summarize(shapeGames({ pods: [], gone: [], players: { mc: null, chuckrpg: null, rareicon: null } }, NOW)).players).toBeNull();
	});
});

describe('the game at /play', () => {
	const rows = pod('rows-chuckrpg-beta/rows-a');

	it('is its always-ready pod beside ROWS, and the old fleet is not it', () => {
		expect(game('chuckrpg', [pod('chuckrpg/psx-6559454bfb-mp4x4'), rows])).toMatchObject({ state: 'up', down: [] });
		expect(game('chuckrpg', [pod('chuckrpg/psx-6559454bfb-mp4x4', { ready: false }), rows])).toMatchObject({ state: 'partial', down: ['Game server'] });
		expect(game('chuckrpg', [pod('arc-runners/rows-chuckrpg-beta-a'), rows])).toMatchObject({ state: 'partial', down: ['Game server'] });
		const [, ns, pods] = FLEET_QUERIES.ready.match(/namespace=~"([^"]+)",pod=~"([^"]+)"/)!;
		expect('chuckrpg').toMatch(new RegExp(`^(${ns})$`));
		expect('psx-6559454bfb-mp4x4').toMatch(new RegExp(`^(${pods})$`));
	});

	it('is no excuse for a process that should be ready', () => {
		expect(game('rareicon', [pod('rareicon/rareicon-server-a', { ready: false })]).state).toBe('down');
	});
});

describe('a partial answer', () => {
	it('counts the games and pods that are in the sums', () => {
		const games = shapeGames(
			{
				pods: [
					pod('arpg/arpg-server-a'),
					pod('rareicon/rareicon-server-a', { restarts: null }),
					pod('rareicon/rareicon-server-b', { restarts: 0 }),
				],
				gone: [],
				players: { mc: 3, chuckrpg: null, rareicon: null },
			},
			NOW,
		);
		const s = summarize(games);
		expect(s).toMatchObject({
			players: 3,
			playersRead: { read: 1, of: 3 },
			restarts: 0,
			restartsRead: { read: 2, of: 3 },
		});
		expect(statValues(s).restarts).toMatchObject({ value: '0', note: 'Read for 2 of 3 pods' });
	});
});

describe('replaced pods', () => {
	const zone = 'chuckrpg/psx-6559454bfb-';
	const read = (gone: string[] | null, restarts: number | null = 0) =>
		shapeGames(
			{
				pods: [pod(`${zone}zmcbt`, { restarts }), pod('rows-chuckrpg-beta/rows-1', { restarts })],
				gone,
				players: { mc: null, chuckrpg: null, rareicon: null },
			},
			NOW,
		);
	const chuck = (html: string) => html.split('<tr>').find((r) => r.includes('ChuckRPG'))!;

	it('are told beside the restarts, which a new pod starts again from zero', () => {
		const games = read([`${zone}5m2jd`, `${zone}8kbtm`]);
		expect(statValues(summarize(games)).restarts).toMatchObject({ value: '0', note: 'ChuckRPG: 2 pods replaced' });
		expect(chuck(rowsHtml(games))).toContain('0, 2 replaced');
	});

	it('leave a quiet day reading none', () => {
		expect(statValues(summarize(read([]))).restarts.note).toBe('None');
		expect(chuck(rowsHtml(read([])))).not.toContain('replaced');
	});

	it('are not called none when they or the restarts could not be read', () => {
		expect(statValues(summarize(read(null))).restarts.note).toBe('None in the pods running now');
		expect(statValues(summarize(read([], null))).restarts).toMatchObject({ value: '—', note: 'Could not be read' });
	});
});

describe('GAMES', () => {
	it('has a row for the ARPG server, and asks the cluster about it', () => {
		expect(game('arpg', [pod('arpg/arpg-server-z682m-plfs8')]).state).toBe('up');
		expect(game('arpg', [pod('arpg/arpg-web-698887464c-dfbwn')]).state).toBe('down');
		const [, ns, pods] = FLEET_QUERIES.ready.match(/namespace=~"([^"]+)",pod=~"([^"]+)"/)!;
		expect('arpg').toMatch(new RegExp(`^(${ns})$`));
		expect('arpg-server-z682m-plfs8').toMatch(new RegExp(`^(${pods})$`));
	});
});

describe('verdict', () => {
	const read = (mc: number | null, chuckrpg: number | null, rareicon: number | null = null) => {
		const up = GAMES.flatMap((g) => g.parts).map((p) => pod(p.pod.source.replace(/[\^]|\\/g, '').concat('a')));
		return verdict(summarize(shapeGames({ pods: up, gone: [], players: { mc, chuckrpg, rareicon } }, NOW)));
	};

	it('speaks only for the games that reported players', () => {
		expect(read(0, null)).toMatchObject({ title: 'All 4 games are up', text: 'No players in Minecraft.' });
		expect(read(1, 0).text).toBe('1 player in Minecraft and ChuckRPG.');
		expect(read(1, 0, 4).text).toBe('5 players in Minecraft, ChuckRPG and RareIcon.');
		expect(read(null, null).text).toBe('');
	});
});

describe('rowsHtml', () => {
	it('writes the same rows before and after the first answer', () => {
		const rows = (h: string) => h.match(/<tr>/g)!.length;
		expect(rows(rowsHtml(null))).toBe(GAMES.length);
		expect(rows(rowsHtml(shapeGames({ pods: [], gone: [], players: { mc: 0, chuckrpg: 0, rareicon: 0 } }, NOW)))).toBe(GAMES.length);
	});
});

describe('a cluster that could not be read', () => {
	it('is unknown, neither down nor still loading', () => {
		const html = rowsHtml(null, true);
		expect(html.match(/>Unknown</g)).toHaveLength(GAMES.length);
		expect(html).not.toMatch(/Down|…/);
		expect(statValues(null, true).up).toEqual({ value: '—', note: 'Could not be read' });
	});
});

describe('loadFleet', () => {
	const sample = (value: number): Sample => ({ metric: { namespace: 'rareicon', pod: 'rareicon-server-a' }, value });

	it('keeps readiness when every other figure fails', async () => {
		const r = await loadFleet('t', {
			vector: async (_t, q) => {
				if (q.includes('status_ready') || q.includes('status_running')) return [sample(1)];
				throw new Error('HTTP 502');
			},
			mcPlayers: async () => {
				throw new Error('HTTP 503');
			},
			chuckrpgPlayers: async () => 2,
			rareiconPlayers: async () => 1,
		});
		expect(r.pods).toEqual([{ key: 'rareicon/rareicon-server-a', ready: true, running: true, started: null, restarts: null, memory: null, cpu: null }]);
		expect(r.gone).toBeNull();
		expect(r.players).toEqual({ mc: null, chuckrpg: 2, rareicon: 1 });
	});

	it('finds the pods of the last day that are no longer there', async () => {
		const at = (pod: string): Sample => ({ metric: { namespace: 'arc-runners', pod }, value: 1 });
		const r = await loadFleet('t', {
			vector: async (_t, q) => (q.includes('last_over_time') ? [at('mc-lobby-a'), at('mc-lobby-b')] : [at('mc-lobby-b')]),
			mcPlayers: async () => 0,
			chuckrpgPlayers: async () => 0,
			rareiconPlayers: async () => 0,
		});
		expect(r.gone).toEqual(['arc-runners/mc-lobby-a']);
	});

	it('leaves out the retired fleet that the selector still matches', async () => {
		const at = (namespace: string, pod: string): Sample => ({ metric: { namespace, pod }, value: 1 });
		const old = at('arc-runners', 'rows-chuckrpg-beta-cj4n8-zmcbt');
		const r = await loadFleet('t', {
			vector: async (_t, q) =>
				q.includes('last_over_time')
					? [old, at('arc-runners', 'rows-chuckrpg-beta-cj4n8-5m2jd'), at('chuckrpg', 'psx-a')]
					: [old, at('chuckrpg', 'psx-a'), at('rows-chuckrpg-beta', 'rows-a')],
			mcPlayers: async () => 0,
			chuckrpgPlayers: async () => 0,
			rareiconPlayers: async () => 0,
		});
		expect(r.pods.map((p) => p.key)).toEqual(['chuckrpg/psx-a', 'rows-chuckrpg-beta/rows-a']);
		expect(r.gone).toEqual([]);
		const [, ns, pods] = FLEET_QUERIES.ready.match(/namespace=~"([^"]+)",pod=~"([^"]+)"/)!;
		expect('arc-runners').toMatch(new RegExp(`^(${ns})$`));
		expect('rows-chuckrpg-beta-cj4n8-zmcbt').toMatch(new RegExp(`^(${pods})$`));
	});

	const quiet = (vector: (q: string) => Sample[]) =>
		loadFleet('t', {
			vector: async (_t, q) => vector(q),
			mcPlayers: async () => 0,
			chuckrpgPlayers: async () => 0,
			rareiconPlayers: async () => 0,
		});

	it('fails when Prometheus has no pod readings at all', async () => {
		await expect(quiet(() => [])).rejects.toThrow('Prometheus has no pod readings');
		await expect(quiet((q) => (q.includes('last_over_time') ? [sample(1)] : []))).rejects.toThrow('Prometheus has no pod readings');
	});

	it('finds the games down when the cluster reports pods and none is theirs', async () => {
		const r = await quiet((q) => (q === FLEET_QUERIES.any ? [{ metric: {}, value: 240 }] : []));
		expect(r.pods).toEqual([]);
		expect(shapeGames(r, NOW).map((g) => g.state)).toEqual(GAMES.map(() => 'down'));
	});

	it('fails when readiness cannot be read', async () => {
		await expect(
			loadFleet('t', {
				vector: async () => {
					throw new Error('HTTP 502');
				},
				mcPlayers: async () => 0,
				chuckrpgPlayers: async () => 0,
				rareiconPlayers: async () => 0,
			}),
		).rejects.toThrow('HTTP 502');
	});
});

describe('zoneCount', () => {
	it('adds every zone, and is no count when none answered', () => {
		expect(zoneCount([{ metric: { pod: 'psx-a' }, value: 2 }, { metric: { pod: 'psx-b' }, value: 1 }])).toBe(3);
		expect(zoneCount([{ metric: {}, value: 0 }])).toBe(0);
		expect(() => zoneCount([])).toThrow('no zone reported');
	});
});

describe('mcCount', () => {
	const at = NOW / 1000 - 10;
	const server = (name: string, online: number, reachable = true) => ({ server: name, online, max: reachable ? 50 : 0, reachable });

	it('is the network total while every server answers', () => {
		expect(mcCount({ online: 3, cached_at: at, servers: [server('lobby', 0), server('survival', 3)] }, NOW)).toBe(3);
	});

	it('is no count when a server did not answer, which the API sends as zero players', () => {
		expect(() => mcCount({ online: 0, cached_at: at, servers: [server('lobby', 0), server('survival', 0, false)] }, NOW)).toThrow('survival did not answer');
		expect(() => mcCount({ online: 0, cached_at: at, servers: [] }, NOW)).toThrow('no recent report');
	});

	it('is no count once the API has stopped asking', () => {
		expect(() => mcCount({ online: 3, cached_at: at - 600, servers: [server('survival', 3)] }, NOW)).toThrow('no recent report');
	});
});

describe('rareiconCount', () => {
	const row = (timestamp: string, players: number, environment = 'production') => ({
		timestamp,
		project: 'rareicon',
		platform: 'web',
		release: '0.1.106',
		environment,
		name: 'tick_time',
		url: '',
		session_id: '',
		extra: JSON.stringify({ players, bodies: 84 }),
	});

	it('reads the newest production report', () => {
		const rows = [row('2026-11-24 05:59:20.916', 2), row('2026-11-24 05:59:50.916', 3), row('2026-11-24 05:59:55.000', 9, 'dev')];
		expect(rareiconCount(rows, NOW)).toBe(3);
	});

	it('has no count once the reports stop, or when none names one', () => {
		expect(() => rareiconCount([row('2026-11-24 05:55:00.000', 3)], NOW)).toThrow('no recent report');
		expect(() => rareiconCount([], NOW)).toThrow('no recent report');
		expect(() => rareiconCount([{ ...row('2026-11-24 05:59:50.000', 3), extra: '{}' }], NOW)).toThrow('no recent report');
	});
});
