import { Mesh, MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL, BLOCK } from './dungeon';
import { FLOORS } from './floors';
import { looker, round } from './look.fixture';
import { APART, stairs } from './stairs';
import { Walker } from './walker';
import { Chambers } from './chambers';
import { block } from './layout';
import { PROPS } from './props';
import { built } from './shaft';
import { Warren } from './warren';

/** The first block of the cave. */
const CAVE = APART * FLOORS.findIndex((f) => f.cave);
const PLACES = Array.from({ length: 200 }, (_, i) => [i % 7, CAVE + (i % 10) - 5, Math.floor(i / 10) - 10] as const);
const middle = (x: number, z: number) => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL });
const drawn = (w: Warren, at: { x: number; z: number }, far: number) => {
	const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
	c.update(at, Infinity);
	return looker(c.group.children, at, far);
};

describe('the caves', () => {
	it('have nothing in them that was built, but altars to pray at, things worth finding and the room of the lift', () => {
		const all = PLACES.map(([s, x, z]) => block(s, x, z));
		// The lift's room is built, and has doors of its own.
		const lifts = (seed: number, p: { x: number; z: number }) => [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dz]) => built(seed)(Math.floor(p.x / CELL) + dx, Math.floor(p.z / CELL) + dz));
		const kinds = new Set(all.flatMap((b, n) => b.props.filter((p) => p.kind !== 'door' || !lifts(PLACES[n][0], p)).map((p) => p.kind)));
		expect([...kinds].sort()).toEqual(['altar', 'candle', 'chest', 'spire']);
		const lit = all.reduce((n, b) => n + b.torches.filter((t) => !t.altar).length, 0) / all.length;
		const above = PLACES.reduce((n, [s, x, z]) => n + block(s, x - CAVE, z).torches.length, 0) / all.length;
		expect(lit).toBeLessThan(above / 3);
		expect(all.reduce((n, b) => n + b.foes.length, 0) / all.length).toBeGreaterThan(0.3);
	});

	it('join all their floor', () => {
		for (const [s, bx, bz] of PLACES) {
			const { open } = block(s, bx, bz);
			const seen = new Set([open.indexOf(1)]);
			for (const c of seen)
				for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
					const [x, z] = [(c % BLOCK) + dx, Math.floor(c / BLOCK) + dz];
					if (x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && open[z * BLOCK + x]) seen.add(z * BLOCK + x);
				}
			expect(seen.size).toBe(open.reduce((n, o) => n + o, 0));
		}
	});

	it('are closed all round, where the stairs come in as well', () => {
		const w = new Warren(3);
		const [up] = stairs(w.seed, CAVE, 0).filter((s) => !s.down);
		const entry = middle(up.x + 2, up.z - 1);
		const look = drawn(w, entry, 26);
		let [cells, looks] = [0, 0];
		for (let z = up.z - 6; z < up.z + 3; z++)
			for (let x = up.x - 3; x < up.x + 7; x++) {
				if (!w.open(x, z) || (w.stair(x, z) && x !== up.x + 2)) continue;
				cells++;
				const p = middle(x, z);
				const eye = new Vector3(p.x, w.footing.ground(p, 0.3, 0) + 1.5, p.z);
				for (const way of round(40)) {
					// Only where the level itself says there is something near.
					if (!w.footing.struck(eye, eye.clone().addScaledVector(way, 9))) continue;
					looks++;
					// One that skims a corner may go on a long way, but not out of the rock.
					expect(look(eye, way)).toBeLessThan(40);
				}
			}
		expect(cells).toBeGreaterThan(25);
		expect(looks).toBeGreaterThan(500);
	});

	it('stop what is thrown where the rock is drawn, and never have the player in it', () => {
		const off: number[] = [];
		let near = Infinity;
		for (const seed of [3, 4]) {
			const w = new Warren(seed);
			const [up] = stairs(w.seed, CAVE, 0).filter((s) => !s.down);
			const at = middle(up.x + 2, up.z - 1);
			const look = drawn(w, at, 30);
			const me = new Walker(at.x, at.z, w.footing);
			for (let i = 0; i < 2000; i++) {
				const a = Math.floor(i / 45) * 2.4;
				me.step(1 / 30, Math.cos(a), Math.sin(a));
				if (i % 9 || Math.hypot(me.x - at.x, me.z - at.z) > 18 || w.stair(Math.floor(me.x / CELL), Math.floor(me.z / CELL))) continue;
				const eye = new Vector3(me.x, me.y + 1.62, me.z);
				for (const way of round(8)) {
					const far = look(eye, way);
					near = Math.min(near, far);
					const face = w.footing.struck(eye, eye.clone().addScaledVector(way, 12));
					if (far < 8 && face && !face.of) off.push(Math.abs(face.at.distanceTo(eye) - far));
				}
			}
		}
		off.sort((a, b) => a - b);
		expect(off.length).toBeGreaterThan(500);
		expect(off[Math.floor(off.length * 0.8)]).toBeLessThan(0.25);
		expect(near).toBeGreaterThan(0.06);
	});

	it('hang a torch on the rock itself', () => {
		const w = new Warren(3);
		let hung = 0;
		for (let x = CAVE * BLOCK; x < CAVE * BLOCK + BLOCK; x++)
			for (let z = 0; z < BLOCK; z++) {
				if (!w.open(x, z) || w.stair(x, z)) continue;
				const p = middle(x, z);
				for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
					const t = w.bare(new Vector3(p.x, 1.6, p.z), new Vector3(p.x + dx * 2, 1.7, p.z + dz * 2));
					if (!t) continue;
					hung++;
					expect([Math.floor(t.x / CELL), Math.floor(t.z / CELL)]).toEqual([x, z]);
				}
			}
		expect(hung).toBeGreaterThan(20);
	});

	it('are light enough to draw and quick enough to build a few rows a frame', () => {
		const w = new Warren(3);
		const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
		const at = middle(CAVE * BLOCK + 8, 8);
		c.update(at, Infinity);
		for (const m of c.group.children) if (m instanceof Mesh) expect(m.geometry.index!.count / 3).toBeLessThan(30000);
		expect(PROPS.spire.blows).toBe(0);
	});
});
