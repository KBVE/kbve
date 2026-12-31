import { InstancedMesh, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import type { Sun } from '../day';
import { felled, felling, lain, named, over, type Lain } from '../felling';
import { Forest, stood } from '../forest';
import type { Game } from '../game';
import type { Shards } from '../shards';
import { DETAILS, KINDS, SHADE, shape } from '../tree';
import { ground, woods, type Tree } from '../valley';
import { bucking } from './bucking';
import { lopping } from './lopping';

const forest = new Forest({ uniforms: {} } as Sun);
const trees = (['spreading', 'pine'] as const).map((build) => woods().find((w) => KINDS[w.kind].build === build && !KINDS[w.kind].dead)!);
forest.plant(trees);
for (const { kind } of trees) [...DETAILS, SHADE].forEach((d, i) => forest.grown(kind, i, shape(KINDS[kind], d)));

function set(t: Tree, lies: Partial<Lain> = {}) {
	const [scene, camera] = [new Scene(), new PerspectiveCamera()];
	const spilt: { ref: string; count: number; from?: { kind: string; id: string; by?: string } }[] = [];
	const taught: number[] = [];
	const feet = new Vector3(t.x, t.y, t.z);
	const game = { stage: { camera }, feet, rides: null, skills: { level: () => 5, gain: (_: string, xp: number) => (taught.push(xp), null) }, pack: { news: [] }, drops: { spill: (_: unknown, __: number, what: typeof spilt) => spilt.push(...what) } } as unknown as Game;
	const gone = new Map([[named(t), 1200]]);
	felled.gone = gone;
	const lop = lopping(game, scene, forest, gone, { burst() {}, floor: 0 } as unknown as Shards);
	const buck = bucking(game, scene, forest, gone, lop);
	const way = new Vector3(1, 0, 0);
	const hinge = new Vector3(t.x, t.y + 0.87, t.z);
	const kept = { way: Math.PI / 2, face: Math.PI / 2, flat: 1.5, many: 3, cut: 0, flaws: 0, ...lies };
	const by = over(hinge, way, kept.flat).multiply(stood(t));
	let butts = 1;
	buck.lay({ t, a: felling(t), lain: kept, by, base: forest.apart(t.kind)!.crown, butt: { all: [], drop: () => void butts-- }, cut: 0.87 });
	const l = buck.at(named(t))!;
	const drawn = () => scene.children.filter((o) => o instanceof InstancedMesh).length;
	/** Looks at a place from the side of the trunk and a little over it. */
	const eye = (at: Vector3) => {
		camera.position.copy(at).add(new Vector3(0, 0.9, 1.2));
		return at.clone().sub(camera.position).normalize();
	};
	const at = (look: Vector3) => buck.aim(look, 2.2, () => 0);
	return { camera, buck, lop, gone, spilt, taught, feet, l, drawn, eye, at, kept, by, butts: () => butts };
}
afterEach(() => {
	felled.gone = new Map();
	felled.moves.clear();
});
/** Cuts logs until none is left, the boughs in the way first. */
function works(s: ReturnType<typeof set>): number {
	let strokes = 0;
	while (s.l.goes === null && strokes < 200) {
		const on = s.at(s.eye(s.buck.mark(s.l, Infinity)!.at));
		expect(on).not.toBeNull();
		s.buck.strike(on!.l, on!);
		strokes++;
	}
	return strokes;
}

describe('a felled tree', () => {
	it('is cut up log by log from its foot, then is gone, and gives what it did when it went by itself', () => {
		for (const t of trees) {
			const s = set(t);
			expect(s.drawn()).toBe(2);
			const strokes = works(s);
			expect(strokes).toBeGreaterThanOrEqual(6);
			expect(strokes).toBeLessThan(60);
			expect(s.butts()).toBe(0);
			expect(s.spilt.filter(({ ref }) => ref === 'log').reduce((n, { count }) => n + count, 0)).toBeGreaterThanOrEqual(3);
			expect(s.taught).toHaveLength(3);
			expect(new Set(s.spilt.map(({ from }) => `${from?.kind} ${from?.id}`))).toEqual(new Set([`growth tree ${named(t)}`]));
			for (const { ref, from } of s.spilt) expect(from?.by).toBe(ref === 'log' ? felling(t).ref : ref === 'bark' ? 'strip-bark' : `gather-${ref}`);
			expect(s.buck.keeps()).toEqual({});
			for (let i = 0; i < 60 * 9; i++) [s.buck.update(1 / 60), s.lop.update(1 / 60, new Map())];
			expect(s.drawn()).toBe(0);
			expect([...s.gone.keys()]).toEqual([named(t)]);
		}
	});

	it('gives more for a bough that is cut off than for one left on its log', () => {
		const s = set(trees[0]);
		const b = s.lop.known(s.l.t)[0];
		const cut = b.from.clone().lerp(b.to, b.cut).applyMatrix4(s.by);
		for (const from of [[0, 1.2, 0.4], [0, 0.4, 1.2], [0, 0.4, -1.2], [-0.6, 0.9, 0], [0.6, 0.9, 0]]) {
			for (let k = 0; k < 9 && !s.gone.has(`${s.l.name}#${b.n}`); k++) {
				const eye = cut.clone().add(new Vector3(...(from as [number, number, number])));
				const look = cut.clone().sub(eye).normalize();
				s.camera.position.copy(eye);
				const on = s.at(look);
				if (on?.bough?.b.n !== b.n) break;
				s.buck.strike(on.l, on);
			}
		}
		expect(s.gone.has(`${s.l.name}#${b.n}`)).toBe(true);
		for (let i = 0; i < 60 * 9; i++) s.lop.update(1 / 60, new Map());
		expect(s.spilt.filter(({ ref }) => ref === 'branches').length).toBeGreaterThanOrEqual(1);
		expect(s.drawn()).toBe(2);
	});

	it('is only cut at its mark', () => {
		const s = set(trees[0]);
		const mark = s.buck.mark(s.l, Infinity)!.at;
		const on = s.at(s.eye(mark.clone().add(new Vector3(-0.4, 0, 0))));
		expect(on?.trunk?.good).toBe(false);
		expect(s.buck.strike(on!.l, on!)).toBe('wide');
		expect(s.l.cut).toBeNull();
	});

	it('keeps whoever walks into its trunk out of it', () => {
		const s = set(trees[0]);
		const { at, r } = s.buck.mark(s.l, Infinity)!;
		s.feet.set(at.x, Math.min(ground(at), at.y - 0.5), at.z + 0.05);
		s.buck.update(1 / 60);
		expect(Math.hypot(s.feet.x - at.x, s.feet.z - at.z)).toBeGreaterThan(r + 0.2);
		s.feet.set(at.x, at.y + r, at.z);
		s.buck.update(1 / 60);
		expect(s.feet.z).toBe(at.z);
	});

	it('is as it was left once a save is taken up, and is not without its stump', () => {
		const s = set(trees[0], { cut: 1 });
		const kept = JSON.parse(JSON.stringify(s.buck.keeps()));
		expect(lain(kept, s.gone).get(s.l.name)).toEqual(s.kept);
		expect(lain(kept, new Map()).size).toBe(0);
		expect(lain({ a: { way: 1 } as Lain }, new Map([['a', 1]])).size).toBe(0);
		expect(lain(undefined, s.gone).size).toBe(0);
		works(s);
		expect(s.taught).toHaveLength(2);
	});

	it('is not drawn from far off, and is again from near by', () => {
		const s = set(trees[0]);
		s.feet.x += 500;
		s.buck.update(1 / 60);
		expect(s.drawn()).toBe(0);
		s.feet.x -= 500;
		s.buck.update(1 / 60);
		expect(s.drawn()).toBe(2);
		s.buck.leave(s.l.name);
		expect(s.drawn()).toBe(0);
	});
});
