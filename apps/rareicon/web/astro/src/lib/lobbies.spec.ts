import { describe, it, expect } from 'vitest';
import { ago, reported, rooms } from './lobbies';

const APPS = { demo: 3791950, full: 2238370 };

const row = (over: Record<string, unknown> = {}) => ({
	app_id: 3791950,
	lobby_id: '109775241000000001',
	host_steamid: '76561197960287930',
	host_name: 'alice',
	seats_taken: 2,
	seats_total: 4,
	started: false,
	protocol: '1234',
	mode: 'coop',
	world: null,
	seed: null,
	age_seconds: 125,
	join_url: 'steam://joinlobby/3791950/109775241000000001/76561197960287930',
	...over,
});

describe('rooms', () => {
	it('reads a room into what the page shows, ids kept exact', () => {
		const [room] = rooms({ lobbies: [row()] }, APPS);
		expect(room).toEqual({
			key: '76561197960287930/109775241000000001',
			host: 'alice',
			world: null,
			seats: '2 of 4',
			full: false,
			started: false,
			build: 'demo',
			age: '2 minutes ago',
			join: 'steam://joinlobby/3791950/109775241000000001/76561197960287930',
			steamid: '76561197960287930',
			lobby: '109775241000000001',
		});
	});

	it('builds the join link itself rather than following the one sent', () => {
		const [room] = rooms({ lobbies: [row({ join_url: 'https://elsewhere.example/' })] }, APPS);
		expect(room.join).toBe('steam://joinlobby/3791950/109775241000000001/76561197960287930');
	});

	it('drops a row it cannot stand behind', () => {
		const bad = [
			row({ app_id: 480 }),
			row({ lobby_id: '1/../2' }),
			row({ lobby_id: 109775241 }),
			row({ host_steamid: 'x' }),
			row({ host_name: '‮\n' }),
			row({ seats_total: 'four' }),
			row({ age_seconds: -1 }),
			null,
		];
		expect(rooms({ lobbies: bad }, APPS)).toEqual([]);
	});

	it('names the build and cleans a name', () => {
		const [room] = rooms({ lobbies: [row({ app_id: 2238370, host_name: ` bo‮b${'x'.repeat(40)} `, started: true })] }, APPS);
		expect(room.build).toBe('full');
		expect(room.started).toBe(true);
		expect(room.host.startsWith('bobx')).toBe(true);
		expect(Array.from(room.host)).toHaveLength(32);
	});

	it('refuses an answer that is not a list', () => {
		expect(() => rooms({}, APPS)).toThrow();
		expect(() => rooms(null, APPS)).toThrow();
	});
});

describe('ago', () => {
	it('says an age in words', () => {
		expect(ago(5)).toBe('just now');
		expect(ago(60)).toBe('a minute ago');
		expect(ago(600)).toBe('10 minutes ago');
		expect(ago(3600)).toBe('an hour ago');
		expect(ago(7300)).toBe('2 hours ago');
	});
});

describe('reported', () => {
	it('reads the door\'s answer to a report', () => {
		expect(reported(204)).toBe('sent');
		expect(reported(429)).toBe('again');
		expect(reported(401)).toBe('signin');
		expect(reported(403)).toBe('failed');
		expect(reported(503)).toBe('failed');
	});
});
