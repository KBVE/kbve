import { expect, it } from 'vitest';
import type { Vector3 } from 'three';
import { Chase } from './chase';
import { DOORS } from './doorways';
import { GIRTH, unhoused, type Horse } from './horse';
import { mounted, ride } from './ride';
import { turns } from './search';
import { fastest, tread } from './slope';
import { footing, road } from './valley';

it.each([
	[{ x: 98.38, z: 230.94, yaw: 0.494 }, { x: 82.85, z: 244.17 }],
	[{ x: 98.26, z: 231.39, yaw: 1.686 }, { x: 85.21, z: 245.25 }],
])('a rider does not ride off from a player who stands where no way leads, at %o', (player, start) => {
	const lead = player as Horse;
	const by = { ...mounted(player.yaw), speed: 0 };
	for (const yaw of [0, 1.5, 3, -1.5]) {
		const chase = new Chase();
		const h = { ...start, own: 1, yaw } as Horse;
		const r = mounted(yaw);
		const far = () => Math.hypot(h.x - lead.x, h.z - lead.z);
		const began = far();
		let most = 0;
		for (let t = 0; t < 60; t += 1 / 30) {
			turns.frame();
			ride(r, 1 / 30, chase.reins(h, r, lead, by, 1 / 30));
			h.yaw = r.yaw;
			if (!tread(h, r.yaw, r.speed / 30)) r.speed = 0;
			footing.collide(h as unknown as Vector3, GIRTH);
			unhoused(h, GIRTH);
			most = Math.max(most, far() - began);
		}
		expect(most, 'metres farther off than it began').toBeLessThan(16);
		expect(far() - began, 'and at the end').toBeLessThan(5);
	}
});

it.each([5, 3])('riders who come at a gallop to a player who stands by house %i soon stand there too', (house) => {
	const { way, nx, nz } = DOORS.find((d) => d.at === house)!;
	const took: number[] = [];
	const far: number[] = [];
	for (let n = 0; n < 24; n++) {
		const lead = { x: way.x + nx * 5, z: way.z + nz * 5, yaw: (n * Math.PI) / 4 } as Horse;
		const by = { ...mounted(lead.yaw), speed: 0 };
		const toward = Math.atan2(nx, nz) + ((n % 3) - 1) * 0.6;
		const start = { x: lead.x + Math.sin(toward) * 12, z: lead.z + Math.cos(toward) * 12 };
		const h = { ...start, own: n % 2, yaw: toward + Math.PI } as Horse;
		const r = { ...mounted(h.yaw), speed: 12 };
		const chase = new Chase();
		let moved = 0;
		for (let t = 0; t < 40; t += 1 / 60) {
			turns.frame();
			ride(r, 1 / 60, chase.reins(h, r, lead, by, 1 / 60));
			h.yaw = r.yaw;
			if (!tread(h, r.yaw, r.speed / 60)) r.speed = 0;
			footing.collide(h as unknown as Vector3, GIRTH);
			unhoused(h, GIRTH);
			if (Math.abs(r.speed) > 0.3) moved = t;
		}
		took.push(Math.round(moved));
		far.push(Math.round(Math.hypot(h.x - lead.x, h.z - lead.z) * 10) / 10);
	}
	expect(took.filter((t) => t > 15), `seconds, of ${took}`).toEqual([]);
	expect(far.filter((m) => m > 8), `metres from the player at the end, of ${far}`).toEqual([]);
});

it.each([
	[87.5, 0],
	[112.5, 1],
	[125, 1],
])('a rider behind a player who gallops through the village from %d does not ride back round the houses', (from, own) => {
	const lead = { x: road(from), z: from, yaw: 0 } as Horse;
	const by = { ...mounted(0), speed: 12 };
	const h = { x: road(from - 60), z: from - 60, own, yaw: 0 } as Horse;
	const r = { ...mounted(0), speed: 12 };
	const chase = new Chase();
	const goes = (on: Horse, as: typeof r) => {
		on.yaw = as.yaw;
		if (!tread(on, as.yaw, as.speed / 30)) as.speed = 0;
		footing.collide(on as unknown as Vector3, GIRTH);
		unhoused(on, GIRTH);
	};
	const far: number[] = [];
	for (let k = 0; k < 26 * 30; k++) {
		// Enough for any search, so that it does not matter what the tests before this one learnt of the ground.
		turns.frame(1000);
		const off = Math.atan2(road(lead.z + 8) - lead.x, 8) - by.yaw;
		ride(by, 1 / 30, { ahead: 1, spurs: true, looks: by.yaw, steer: Math.max(-1, Math.min(1, -2 * Math.atan2(Math.sin(off), Math.cos(off)))), most: fastest(lead, by.yaw) });
		goes(lead, by);
		ride(r, 1 / 30, chase.reins(h, r, lead, by, 1 / 30));
		goes(h, r);
		far.push(Math.hypot(h.x - lead.x, h.z - lead.z));
	}
	const late = far.slice(-8 * 30);
	expect(late.reduce((a, b) => a + b) / late.length, 'metres off the player in the last 8 s').toBeLessThan(110);
});
