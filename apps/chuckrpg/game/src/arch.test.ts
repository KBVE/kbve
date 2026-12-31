import { describe, expect, it } from 'vitest';
import { MeshBasicMaterial, Vector3, type ShaderMaterial } from 'three';
import { Arch, exits, OUT } from './arch';
import { Arrows } from './arrows';
import { CELL } from './dungeon';
import { DEEP, HANGS, jambs } from './doorway';
import { BARROWS, footing, GATES, shut } from './valley';
import { from, onward, toward } from './systems/trail';
import { FALL } from './stairs';
import { Walker } from './walker';
import { Warren } from './warren';

describe('the ways out of a dungeon', () => {
	it('are as many as there are barrows, each at the top of stairs that can be walked up from the hall they lead to, and the first where the player starts', () => {
		for (let seed = 1; seed <= 40; seed++) {
			const warren = new Warren(seed * 7919);
			const all = exits(warren.seed);
			expect(all).toHaveLength(BARROWS.length);
			for (const [i, { at, yaw }] of all.entries()) {
				const foot = { x: at.x, z: at.z - 4.5 * CELL };
				if (!i) expect(warren.start).toEqual({ x: expect.closeTo(foot.x, 6), z: expect.closeTo(foot.z, 6) });
				const w = new Walker(foot.x, foot.z, warren.footing);
				let jolt = 0;
				for (let k = 0; k < 400; k++) {
					const was = w.y;
					w.step(1 / 60, 0, 1);
					jolt = Math.max(jolt, Math.abs(w.y - was));
				}
				expect(w.y).toBeCloseTo(at.y, 6);
				expect(at.y).toBe(FALL);
				expect(at.z - w.z).toBeLessThan(0.31);
				expect(jolt).toBeLessThan(0.06);
				expect([warren.open(Math.floor(at.x / CELL), Math.floor((at.z + 1) / CELL)), yaw]).toEqual([false, Math.PI]);
				expect(warren.crossing(w)).toBeNull();
			}
			for (const [i, a] of all.entries()) for (const b of all.slice(i + 1)) expect(Math.hypot(a.at.x - b.at.x, a.at.z - b.at.z)).toBeGreaterThan(25);
		}
	});

	it('lie under the barrows, every one turned and moved from its barrow alike, within a metre', () => {
		for (const seed of [7919, 15838, 99991]) {
			const all = exits(seed);
			const turn = (i: number) => all[i].yaw - Math.atan2(-BARROWS[i].dx, -BARROWS[i].dz);
			const moved = (i: number) => {
				const [c, s] = [Math.cos(turn(0)), Math.sin(turn(0))];
				const { x, z } = BARROWS[i];
				return [all[i].at.x - (x * c + z * s), all[i].at.z - (-x * s + z * c)];
			};
			for (const i of [1, 2]) {
				expect(Math.cos(turn(i) - turn(0))).toBeCloseTo(1, 9);
				expect(Math.hypot(moved(i)[0] - moved(0)[0], moved(i)[1] - moved(0)[1])).toBeLessThan(1);
			}
		}
	});

	it('have jambs that nobody goes through, with room between them, on either side', () => {
		for (const { x, z, dx, dz } of BARROWS) {
			const yaw = Math.atan2(dx, dz);
			const on = (out: number, side: number) => ({ x: x + dx * out + dz * side, z: z + dz * out - dx * side });
			const moved = (at: { x: number; z: number }) => {
				const to = { ...at };
				footing.collide(to, 0.3, 0);
				return Math.hypot(to.x - at.x, to.z - at.z);
			};
			for (const d of [0.35, 0.6, 1.2, 1.7]) for (const side of [-0.6, 0, 0.6]) expect(moved(on(d, side))).toBeLessThan(1e-6);
			for (const j of jambs({ x, z }, yaw, DEEP)) expect(moved(j)).toBeGreaterThan(0.1);
		}
	});
});

describe('the door of a barrow', () => {
	it('lets nobody and nothing by while it is shut, from either side, and all of them once it is open', () => {
		const was = shut.gate;
		for (const [i, { x, z, dx, dz }] of BARROWS.entries()) {
			const out = (d: number) => ({ x: x + dx * d, z: z + dz * d });
			const walks = (a: number, b: number) => {
				const w = new Walker(out(a).x, out(a).z, footing);
				w.y = footing.ground(w, 0.3, 0);
				const way = Math.sign(b - a);
				for (let k = 0; k < 90; k++) w.step(1 / 60, dx * way, dz * way);
				return (w.x - x) * dx + (w.z - z) * dz;
			};
			const eye = (d: number) => new Vector3(out(d).x, footing.ground(out(d), 0, 0) + 1.3, out(d).z);
			shut.gate = (g) => g === GATES[i];
			expect(walks(2.5, 0)).toBeCloseTo(HANGS + 0.38, 2);
			expect(walks(0.35, 3)).toBeCloseTo(HANGS - 0.38, 2);
			for (const [a, b] of [[2.5, 0.3], [0.3, 2.5]]) expect(footing.struck(eye(a), eye(b))?.of).toBe(GATES[i]);
			shut.gate = () => false;
			expect(walks(2.5, 0)).toBeLessThan(0.35);
			expect(walks(0.35, 3)).toBeGreaterThan(3);
			expect(footing.struck(eye(2.5), eye(0.3))).toBeNull();
		}
		shut.gate = was;
	});

	it('is come to from before it, by whoever is off to one side', () => {
		const arch = new Arch(new Vector3(4, 0, 7), Math.PI / 2, [0, 0, 0], new Vector3(), 0);
		const at = { x: 6, z: 10 };
		expect(from(arch, at)).toEqual({ off: expect.closeTo(2 - OUT, 6), side: expect.closeTo(-3, 6) });
		for (let k = 0; k < 400 && from(arch, at).off > 0; k++) {
			const to = toward(arch, at);
			const far = Math.hypot(to.x - at.x, to.z - at.z);
			at.x += ((to.x - at.x) / far) * 0.05;
			at.z += ((to.z - at.z) / far) * 0.05;
			const { off, side } = from(arch, at);
			if (off < DEEP) expect(Math.abs(side)).toBeLessThan(0.4);
		}
		expect(from(arch, at).off).toBeLessThanOrEqual(0);
	});
});

describe('a doorway', () => {
	const arch = (x: number, z: number, yaw: number) => new Arch(new Vector3(x, 0, z), yaw, [0, 0, 0], new Vector3(), 0);
	const [here, there] = [arch(0, 0, 0), arch(50, 20, Math.PI / 2)];

	it('takes whoever presses toward it from as near as the wall lets them, all across it, but not who stands or turns away', () => {
		for (const x of [-0.62, 0, 0.62]) {
			expect(here.takes({ x, z: 0.3 }, { x: 0, z: -0.01 })).toBe(true);
			expect(here.takes({ x, z: 0.3 }, { x: 0, z: 0 })).toBe(false);
			expect(here.takes({ x, z: 0.3 }, { x: 0, z: 0.05 })).toBe(false);
			expect(here.takes({ x, z: 0.5 }, { x: 0, z: -0.05 })).toBe(false);
		}
		expect(here.takes({ x: 0.9, z: 0.3 }, { x: 0, z: -0.05 })).toBe(false);
	});

	it('has whoever walks in come out on the other side without a jump, whichever way they look, and back again', () => {
		const at = new Vector3(0.3, 1.62, 0.9);
		const step = new Vector3(0, 0, -0.05);
		let walked = 0;
		while (!here.takes(at, step) && walked++ < 60) at.add(step);
		const out = here.exit(at, there);
		const on = step.clone().applyAxisAngle(new Vector3(0, 1, 0), out.turn);
		// The first step beyond ends as far before that opening as they would have been behind this one.
		const next = out.at.clone().add(on);
		expect(from(there, next).off).toBeCloseTo(-(at.z - 0.05 - OUT), 6);
		expect(from(there, next).off).toBeGreaterThanOrEqual(0);
		expect(from(there, next).off).toBeLessThan(0.05);
		expect(there.takes(next, on)).toBe(false);
		expect(there.exit(out.at, here).at.distanceTo(at)).toBeLessThan(1e-6);
		// The wall there has nobody pushed further.
		expect(OUT + from(there, next).off).toBeGreaterThan(0.3);
	});

	it('is gone through by what flies into its opening, and leads back to where it came from', () => {
		const [a, b] = [new Vector3(0.2, 1.4, 2), new Vector3(0.2, 1.4, -2)];
		const at = here.crosses(a, b)!;
		expect(at.z).toBeCloseTo(OUT, 6);
		expect(here.crosses(b, a)).toBeNull();
		expect(here.crosses(a.clone().setX(1), b.clone().setX(1))).toBeNull();
		expect(here.crosses(a.clone().setY(2.6), b.clone().setY(2.6))).toBeNull();
		const out = here.map(b, there);
		expect(out.at.x).toBeGreaterThan(50 + OUT);
		expect(there.map(out.at, here).at.distanceTo(b)).toBeLessThan(1e-6);
	});

	it('has an arrow fly on beyond it, as fast and as hard, and one that hits something before it stay', () => {
		const level = { collide: () => {}, ground: () => -5, struck: () => null };
		const [near, far] = [new Arrows(new MeshBasicMaterial() as unknown as ShaderMaterial, level), new Arrows(new MeshBasicMaterial() as unknown as ShaderMaterial, level)];
		const passes = (from: Vector3, to: Vector3) => {
			const at = here.crosses(from, to);
			return at && { at, out: here.map(at, there).at, turns: (way: Vector3) => way.clone().applyAxisAngle(new Vector3(0, 1, 0), here.map(at, there).turn), to: far };
		};
		const shot = () => near.loose(new Vector3(0, 1.4, 2), new Vector3(0, 1.4, -5), 1);
		const { way } = shot();
		for (let i = 0; i < 12; i++) near.update(1 / 60, () => null, null, passes);
		expect([near.list.length, far.list.length]).toEqual([0, 1]);
		const [gone] = far.list;
		expect(gone.way.x).toBeCloseTo(-way.z, 1);
		expect(gone.pull).toBe(1);
		far.update(1 / 60, () => null, null);
		expect(gone.at.x).toBeGreaterThan(50.5);
		shot();
		for (let i = 0; i < 12; i++) near.update(1 / 60, (_, from, to) => (from.z > 0.5 && to.z <= 0.5 ? { at: to.clone(), held: { holds: () => true } } : null), null, passes);
		expect([near.list.length, far.list.length]).toEqual([1, 1]);
	});
});

describe('whoever has lost the player', () => {
	const been = [0, 1, 2, 3, 4].map((x) => ({ x, z: 0 }));

	it('goes by where the player has been, and on to where they are', () => {
		expect(onward(been, { x: 1.1, z: 1 })).toBe(been[3]);
		expect(onward(been, { x: 4, z: 0.2 })).toBe(been[4]);
	});

	it('goes by where they were on its own floor, and by the stairs to another', () => {
		const up = [{ x: 0, y: 0, z: 0 }, { x: 1, y: 0, z: 0 }, { x: 2, y: 1, z: 0 }, { x: 2, y: 2, z: 1 }, { x: 1, y: 3, z: 1 }, { x: 0, y: 3, z: 0.5 }];
		expect(onward(up, { x: 0, y: 0, z: 0.4 })).toBe(up[2]);
		expect(onward(up, { x: 1.9, y: 1.2, z: 0.2 })).toBe(up[4]);
		expect(onward(up, { x: 1.9, y: 1.2, z: 0.2 }, 1)).toBe(up[3]);
		expect(onward(up, { x: 0, y: -9, z: 0 })).toBeNull();
	});

	it('goes by where the player came by last, where they went there and back', () => {
		const back = [0, 1, 2, 3, 2.1, 1.1, 0.1, -0.9, -1.9].map((x) => ({ x, z: 0 }));
		for (let x = 3; x > -1; x -= 0.05) expect(onward(back, { x, z: 0.1 }, 2, 0.6)!.x, `${x}`).toBeLessThan(x - 0.5);
		expect(onward(back, { x: 2, z: 0 }, 2, 0.6)).toBe(back[6]);
	});

	it('does not go by a later pass on the other side of a wall', () => {
		const pass = (x: number, zs: number[]) => zs.map((z) => ({ x, z }));
		const both = [...pass(-1.1, [4, 3, 2, 1, 0]), ...pass(0.55, [0, 1, 2, 3, 4, 5, 6])];
		const asks: { x: number; z: number }[] = [];
		const free = (to: { x: number; z: number }) => (asks.push(to), to.x < 0);
		expect(onward(both, { x: -0.55, z: 3 }, 2, 0.6)).toBe(both[10]);
		expect(onward(both, { x: -0.55, z: 3 }, 2, 0.6, free)).toBe(both[3]);
		expect(asks, 'only what would win is asked for').toEqual([both[8]]);
	});

	it('does not where the player has not been near', () => {
		expect(onward(been, { x: 2, z: 9 })).toBeNull();
		expect(onward([], { x: 0, z: 0 })).toBeNull();
	});
});
