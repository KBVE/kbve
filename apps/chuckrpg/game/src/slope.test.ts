import { describe, expect, it } from 'vitest';
import { guide, type Rider } from './folk';
import { GIRTH, HEALTH, clearance, foal, graze, home, post, wound, type Horse } from './horse';
import { GAITS, mounted, ride } from './ride';
import { STEEPEST, barred, fastest, rise, steep, tread } from './slope';
import { BARROWS, height, road } from './valley';

const seeded = (n: number) => () => ((n = (n * 1103515245 + 12345) % 2147483648) / 2147483648);

/** Places on ground a horse stands on, each with the way straight up to ground too steep for it close by. */
const faces = (() => {
	const found: { x: number; z: number; up: number }[] = [];
	for (let x = -240; x <= 240; x += 12)
		for (let z = -240; z <= 240; z += 12) {
			if (steep(x, z) > 0.6) continue;
			const up = Math.atan2(height(x + 1, z) - height(x - 1, z), height(x, z + 1) - height(x, z - 1));
			if ([4, 6, 8, 10, 12].some((far) => steep(x + Math.sin(up) * far, z + Math.cos(up) * far) > 1)) found.push({ x, z, up });
		}
	return found;
})();

describe('a horse on a slope', () => {
	it('ridden straight at a mountainside is stopped by it, and can turn back', () => {
		expect(faces.length).toBeGreaterThan(40);
		for (const { x, z, up } of faces) {
			const [at, r] = [{ x, z }, mounted(up)];
			const on = (seconds: number, looks: number) => {
				for (let t = 0; t < seconds; t += 1 / 60) {
					ride(r, 1 / 60, { ahead: 1, spurs: true, looks, most: fastest(at, r.yaw) });
					if (!tread(at, r.yaw, r.speed / 60)) r.speed = 0;
					expect(steep(at.x, at.z)).toBeLessThanOrEqual(STEEPEST);
				}
			};
			on(6, up);
			const was = { ...at };
			for (let t = 0; t < 4; t += 1 / 60) ride(r, 1 / 60, { ahead: 0, spurs: false, looks: 0, steer: 1 });
			r.yaw = up + Math.PI;
			on(3, r.yaw);
			expect(Math.hypot(at.x - was.x, at.z - was.z)).toBeGreaterThan(2);
		}
	});

	it('goes slower the steeper it climbs', () => {
		const climbs = faces.map(({ x, z, up }) => ({ rises: rise({ x, z }, up), most: fastest({ x, z }, up) }));
		for (const { rises, most } of climbs) {
			if (rises > 0.35) expect(most).toBeLessThan(GAITS.Canter);
			if (rises > 0.5) expect(most).toBeLessThan(GAITS.Trot);
		}
		expect(fastest(home, 0)).toBeGreaterThan(GAITS.Canter);
	});

	it('comes down from where it should not be, and goes no higher', () => {
		const high = { x: 0, z: 0 };
		for (let x = 60; x < 400 && steep(high.x, high.z) < 1.1; x += 2) [high.x, high.z] = [x, 40];
		const up = Math.atan2(height(high.x + 1, high.z) - height(high.x - 1, high.z), height(high.x, high.z + 1) - height(high.x, high.z - 1));
		const by = (yaw: number) => ({ x: high.x + Math.sin(yaw) * 0.1, z: high.z + Math.cos(yaw) * 0.1 });
		expect([barred(high, by(up)), barred(high, by(up + Math.PI))]).toEqual([true, false]);
	});

	it('goes the road from end to end, and to every barrow', () => {
		const goes = (from: { x: number; z: number }, way: { x: number; z: number }[]) => {
			const [at, r] = [{ ...from }, mounted(0)];
			const rider: Rider = { horse: '', up: true, way: [...way], nearest: Infinity, stuck: 0 };
			for (let t = 0; t < 1200 && rider.way.length; t += 1 / 20) {
				ride(r, 1 / 20, { ...guide(rider, at, r, 1 / 20), most: fastest(at, r.yaw) });
				if (!tread(at, r.yaw, r.speed / 20)) r.speed = 0;
			}
			const end = way[way.length - 1];
			return Math.hypot(at.x - end.x, at.z - end.z);
		};
		const along = (a: number, b: number) => Array.from({ length: Math.ceil(Math.abs(b - a) / 8) + 1 }, (_, i) => a + Math.sign(b - a) * Math.min(i * 8, Math.abs(b - a))).map((z) => ({ x: road(z), z }));
		expect(goes({ x: road(-600), z: -600 }, along(-600, 600))).toBeLessThan(3);
		expect(goes({ x: road(600), z: 600 }, along(600, -600))).toBeLessThan(3);
		for (const b of BARROWS) {
			const door = { x: b.x + b.dx * 8, z: b.z + b.dz * 8 };
			expect(goes(post, [...along(post.z, door.z), door])).toBeLessThan(3);
		}
	});

	it('does not run up a mountainside from a fright or a wound', () => {
		for (const [i, { x, z, up }] of faces.entries()) {
			if (Math.max(Math.abs(x), Math.abs(z)) > 110 || clearance({ x, z }) < GIRTH / 2) continue;
			const random = seeded(i + 1);
			const h: Horse = { ...foal(0, random), x, z, health: HEALTH };
			const me = { x: x - Math.sin(up) * 5, z: z - Math.cos(up) * 5, speed: 4 };
			if (i % 2) wound(h, 1, { x: Math.sin(up), z: Math.cos(up) });
			for (let t = 0; t < 8; t += 1 / 30) {
				graze(h, 1 / 30, home, me, random);
				expect(steep(h.x, h.z)).toBeLessThanOrEqual(STEEPEST);
			}
			expect(Math.hypot(h.x - x, h.z - z)).toBeGreaterThan(3);
		}
	});
});

it('a horse that wants no more than its gait goes as fast as one that asks for all there is', () => {
	let s = 11;
	const dice = () => (s = (s * 16807) % 2147483647) / 2147483647;
	for (let i = 0; i < 3000; i++) {
		const [at, yaw, wants] = [{ x: (dice() - 0.5) * 500, z: (dice() - 0.5) * 500 }, dice() * 7, 1 + dice() * 12];
		expect(Math.min(wants, fastest(at, yaw, wants))).toBe(Math.min(wants, fastest(at, yaw)));
	}
});
