import { describe, expect, it } from 'vitest';
import {
	age,
	eventRowHtml,
	filterServers,
	healthHtml,
	healthTone,
	normalizeState,
	playerRowHtml,
	serverCounts,
	serverRowHtml,
	stats,
	toFleet,
} from './rowsView';

const FLEET = {
	fleet_name: 'rows-chuckrpg-beta',
	game_servers: [
		{ name: 'gs-ready', state: 'Ready', address: '10.0.0.1', port: 7001, age_seconds: 600 },
		{ name: 'gs-old', state: 'Allocated', address: '10.0.0.2', port: 7002, age_seconds: 9000 },
		{ name: 'gs-new', state: 'Allocated', address: '10.0.0.3', port: 7003, age_seconds: 120 },
		{ name: 'gs-down', state: 'Shutdown', address: '', port: 0, age_seconds: 30 },
		{ name: 'gs-boot', state: 'Scheduled', address: '', port: 0, age_seconds: 5 },
	],
};

describe('normalizeState', () => {
	it('reads Agones states loosely', () => {
		expect(normalizeState('Allocated')).toBe('Allocated');
		expect(normalizeState('READY')).toBe('Ready');
		expect(normalizeState('Shutdown')).toBe('Shutdown');
		expect(normalizeState('Starting')).toBe('Scheduled');
		expect(normalizeState('Error')).toBe('Unknown');
		expect(normalizeState(undefined)).toBe('Unknown');
	});
});

describe('toFleet', () => {
	it('puts allocated first and the oldest first within a state', () => {
		const f = toFleet(FLEET);
		expect(f.servers.map((s) => s.name)).toEqual(['gs-old', 'gs-new', 'gs-ready', 'gs-boot', 'gs-down']);
		expect(f.name).toBe('rows-chuckrpg-beta');
		expect(f.error).toBeNull();
	});

	it('carries the error ROWS answers with when Agones is away', () => {
		const f = toFleet({ error: 'Agones not available' });
		expect(f.servers).toEqual([]);
		expect(f.error).toBe('Agones not available');
	});

	it('counts and filters by state', () => {
		const s = toFleet(FLEET).servers;
		expect(serverCounts(s)).toEqual({ all: 5, allocated: 2, ready: 1, shutdown: 1 });
		expect(filterServers(s, 'ready').map((x) => x.name)).toEqual(['gs-ready']);
		expect(filterServers(s, 'all')).toHaveLength(5);
	});
});

describe('stats', () => {
	it('waits with an ellipsis before any answer', () => {
		const s = stats(null, null);
		expect(s.servers).toBe('…');
		expect(s.players).toBe('…');
	});

	it('counts servers and players across zones', () => {
		const s = stats(toFleet(FLEET), {
			total: 3,
			players: [
				{ character_name: 'a', zone_name: 'Hub', zone_instance_id: 1 },
				{ character_name: 'b', zone_name: 'Hub', zone_instance_id: 1 },
				{ character_name: 'c', zone_name: 'Cave', zone_instance_id: 2 },
			],
		});
		expect([s.servers, s.allocated, s.ready, s.players]).toEqual(['5', '2', '1', '3']);
		expect(s.playersNote).toBe('Across 2 zones');
		expect(s.serversNote).toBe('1 starting up');
	});

	it('says so when the world is empty or the fleet did not answer', () => {
		const s = stats(toFleet({ error: 'x' }), { total: 0, players: [] });
		expect(s.playersNote).toBe('Nobody in the world');
		expect(s.serversNote).toBe('Fleet did not answer');
	});
});

describe('age', () => {
	it('reads short and long uptimes', () => {
		expect(age(10)).toBe('under a minute');
		expect(age(600)).toBe('10m');
		expect(age(9000)).toBe('2h 30m');
		expect(age(3 * 86400 + 3600)).toBe('3d 1h');
	});
});

describe('html', () => {
	it('escapes server, player and event text', () => {
		const [s] = toFleet({ game_servers: [{ name: '<b>', state: 'Ready', address: 'h', port: 1, age_seconds: 0 }] }).servers;
		expect(serverRowHtml(s)).toContain('&lt;b&gt;');
		expect(serverRowHtml(s)).toContain('h:1');
		expect(playerRowHtml({ character_name: '<i>', zone_name: null, zone_instance_id: null })).toContain(
			'&lt;i&gt;',
		);
		const ev = eventRowHtml({
			timestamp: '2026-11-22T10:00:00Z',
			event: 'verify_failed',
			zone_instance_id: 4,
			map_name: 'Hub',
			game_server: 'gs-1',
			trigger: 'api',
		});
		expect(ev).toContain('verify failed');
		expect(ev).toContain('data-tone="crit"');
		expect(ev).toContain('Hub, instance 4');
	});

	it('shows the health status and each check', () => {
		const html = healthHtml({
			status: 'degraded',
			version: '1.2.3',
			uptime_seconds: 3600,
			active_sessions: 1,
			checks: {
				postgres: { ok: true, latency_ms: 3 },
				rabbitmq: { ok: true },
				agones: { ok: false, error: 'Not configured' },
			},
		});
		expect(html).toContain('Degraded');
		expect(html).toContain('Version 1.2.3 · up 1h 0m · 1 session');
		expect(html).toContain('3 ms');
		expect(html).toContain('Not configured');
		expect(healthTone('healthy')).toBe('ok');
		expect(healthTone('unhealthy')).toBe('crit');
	});
});
