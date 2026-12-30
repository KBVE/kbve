import { describe, expect, it } from 'vitest';
import {
	appendLog,
	aside,
	buildRequest,
	logHtml,
	mapPlayerList,
	readResult,
	serverHtml,
	serverMeta,
	stats,
	type RawMcPlayerList,
} from './mcView';

const raw: RawMcPlayerList = {
	online: 3,
	max: 120,
	players: [
		{ name: 'alice', uuid: 'u1', skin_url: null, server: 'survival', position: null },
		{ name: 'bob', uuid: 'u2', skin_url: 's2', server: 'survival', position: null },
		{ name: 'carol', uuid: null, skin_url: null, server: 'lobby', position: null },
	],
	servers: [
		{ server: 'survival', online: 2, max: 60, reachable: true },
		{ server: 'creative', online: 0, max: 20, reachable: true },
		{ server: 'lobby', online: 1, max: 40, reachable: true },
		{ server: 'velocity', online: 3, max: 200, reachable: false },
	],
	cached_at: 1_750_000_000,
};

// The live answer on 2026-11-22: two backends, nobody on.
const live: RawMcPlayerList = {
	online: 0,
	max: 50,
	players: [],
	servers: [
		{ server: 'lobby', online: 0, max: 0, reachable: true },
		{ server: 'survival', online: 0, max: 50, reachable: true },
	],
	cached_at: 1_795_384_466,
};

describe('mcView', () => {
	it('joins players onto their server, known servers first', () => {
		const items = mapPlayerList(raw);
		expect(items.map((i) => i.name)).toEqual(['velocity', 'lobby', 'survival', 'creative']);
		expect(items.find((i) => i.name === 'survival')!.players.map((p) => p.name)).toEqual(['alice', 'bob']);
		expect(items[0].players).toEqual([]);
		expect(mapPlayerList({ online: 0, max: 0, players: [], servers: [], cached_at: 0 })).toEqual([]);
	});

	it('falls back to the bare name for an unknown server', () => {
		expect(serverMeta('creative')).toEqual({ label: 'creative', role: '' });
	});

	it('reads the four figures from the API totals', () => {
		const s = stats(live, live.cached_at + 10);
		expect(s.players).toMatchObject({ value: '0', note: 'Nobody is on' });
		expect(s.slots).toMatchObject({ value: '50', note: '50 free' });
		expect(s.up).toMatchObject({ value: '2 of 2', tone: 'ok' });
		expect(s.age).toMatchObject({ value: '10s ago' });
		expect(stats(live, live.cached_at + 120).age.tone).toBe('warn');
		expect(stats(raw, raw.cached_at).up).toMatchObject({ value: '3 of 4', tone: 'warn' });
	});

	it('names what is down in the aside', () => {
		expect(aside(live)).toMatchObject({ tone: 'ok', label: 'Up', title: '0 players online' });
		const a = aside(raw);
		expect(a.tone).toBe('warn');
		expect(a.text).toContain('Velocity proxy not answering');
		expect(a.text).toContain('alice, bob, carol');
		expect(aside({ ...live, servers: live.servers.map((s) => ({ ...s, reachable: false })) }).label).toBe('Down');
	});

	it('does not call a server that did not answer an empty one', () => {
		const cut = (names: string[]): RawMcPlayerList => ({
			...live,
			max: names.includes('survival') ? 0 : 50,
			servers: live.servers.map((s) => (names.includes(s.server) ? { ...s, max: 0, reachable: false } : s)),
		});
		const all = stats(cut(['lobby', 'survival']), live.cached_at);
		expect(all.players).toMatchObject({ value: '—', note: 'No server answered' });
		expect(all.slots).toMatchObject({ value: '—', note: 'No server answered' });
		expect(stats(cut(['survival']), live.cached_at).players).toMatchObject({ value: '0', note: 'Not counting Survival' });
		expect(stats(cut(['survival']), live.cached_at).slots.note).toBe('Not counting Survival');

		const a = aside(cut(['survival']));
		expect(a.title).toBe('0 players on the servers that answered');
		expect(a.text).toBe('Survival not answering.');

		const card = serverHtml(mapPlayerList(cut(['survival']))[1]);
		expect(card).toContain('Unreachable');
		expect(card).toContain('Players unknown');
		expect(card).not.toContain('No players.');
		expect(card).not.toContain('slots');
	});

	it('draws player chips on backends but not on the proxy', () => {
		const [velocity, , survival] = mapPlayerList(raw);
		expect(serverHtml(survival)).toContain('alice');
		expect(serverHtml(velocity)).not.toContain('gs-chip');
		expect(serverHtml({ ...survival, players: [{ name: '<x>', uuid: null }] })).toContain('&lt;x&gt;');
	});

	it('builds only requests the edge function will accept', () => {
		expect(buildRequest('broadcast', 'lobby', { message: '  hello  ' })).toEqual({
			ok: true,
			body: { command: 'admin.broadcast', server: 'lobby', message: 'hello' },
			summary: 'say hello',
		});
		expect(buildRequest('broadcast', 'velocity', { message: 'hi' }).ok).toBe(false);
		expect(buildRequest('broadcast', 'lobby', { message: '' }).ok).toBe(false);
		expect(buildRequest('broadcast', 'lobby', { message: 'x'.repeat(257) }).ok).toBe(false);
		expect(buildRequest('teleport', 'survival', { player: 'Steve', target: 'Alex' })).toMatchObject({
			ok: true,
			body: { command: 'admin.teleport', server: 'survival', player: 'Steve', target_player: 'Alex' },
		});
		expect(buildRequest('teleport', 'survival', { player: 'Steve', target: '0, 64 -12.5' })).toMatchObject({
			ok: true,
			body: { x: 0, y: 64, z: -12.5 },
			summary: 'tp Steve 0 64 -12.5',
		});
		expect(buildRequest('teleport', 'survival', { player: 'Steve;op', target: 'Alex' }).ok).toBe(false);
		expect(buildRequest('teleport', 'survival', { player: 'Steve', target: '1 2' }).ok).toBe(false);
	});

	it('reads success and both kinds of refusal', () => {
		expect(readResult(200, { success: true, response: 'ok' })).toEqual({ ok: true, output: 'ok' });
		expect(readResult(200, { success: true, response: '' }).output).toBe('(no output)');
		expect(readResult(403, { error: 'Access restricted', message: 'This action requires DASHBOARD_MANAGE permission' }).output).toBe(
			'This action requires DASHBOARD_MANAGE permission',
		);
		expect(readResult(403, { error: 'Access denied: ADMIN or service_role required' }).output).toContain('ADMIN');
		expect(readResult(502, null)).toEqual({ ok: false, output: 'HTTP 502' });
		expect(readResult(401, {}).output).toContain('sign in again');
	});

	it('keeps the newest 50 log entries, escaped', () => {
		let log: ReturnType<typeof appendLog> = [];
		for (let i = 0; i < 60; i++) log = appendLog(log, { ts: i, server: 'lobby', summary: `say ${i}`, ok: true, output: '', ms: 1 });
		expect(log).toHaveLength(50);
		expect(log[0].summary).toBe('say 59');
		expect(new Set(log.map((e) => e.id)).size).toBe(50);
		expect(logHtml({ ...log[0], output: '<b>' })).toContain('&lt;b&gt;');
	});
});
