import { describe, expect, it } from 'vitest';
import { BLANK, healthCells } from './reelHealth';
import type { ReelHealth } from './reelService';

const up: ReelHealth = {
	vpn_ok: true,
	trackers: 120,
	inbound_ready: false,
	port_rotations: 0,
	vpn_fail_streak: 0,
	vpn_exit: { public_ip: '192.0.2.1', country: 'Switzerland', city: 'Zurich' },
	counts: { total: 3, leeching: 1, seeding: 2, failed: 0 },
};

describe('reel health', () => {
	it('is blank, not zero, before it is known', () => {
		const c = healthCells(null);
		expect(c.cached.value).toBe(BLANK);
		expect(c.vpn.tone).toBe('');
	});

	it('says where the traffic leaves and what is held', () => {
		const c = healthCells(up);
		expect(c.vpn).toMatchObject({
			value: 'Up',
			note: 'Zurich, Switzerland',
			tone: 'ok',
			title: 'Exit 192.0.2.1',
		});
		expect(c.peers).toMatchObject({
			value: 'Outbound only',
			note: '120 trackers',
		});
		expect([c.cached.value, c.fetching.value]).toEqual(['2', '1']);
	});

	it('puts what is wrong ahead of the rest', () => {
		const c = healthCells({
			...up,
			vpn_ok: false,
			vpn_fail_streak: 1,
			port_rotations: 2,
			inbound_ready: true,
			forwarded_port: 4242,
			trackers: 1,
			counts: { ...up.counts, failed: 3 },
		});
		expect(c.vpn).toMatchObject({
			value: 'Down',
			tone: 'crit',
			note: '1 check failed in a row',
		});
		expect(c.peers).toMatchObject({
			tone: 'warn',
			note: '2 port rotations, 1 tracker',
		});
		expect(c.fetching).toMatchObject({ tone: 'warn', note: '3 failed' });
		expect(
			healthCells({ ...up, inbound_ready: true, forwarded_port: 4242 }).peers
				.note,
		).toBe('Port 4242, 120 trackers');
	});
});
