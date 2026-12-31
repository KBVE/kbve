import { Matrix4, Quaternion, Vector3, type BufferGeometry, type InstancedMesh, type Scene } from 'three';
import { Fall, boughs, bundles, chops, girth, meets, pruned, without, type Bough, type Hack, type Trunk } from '../bough';
import { gives, learns, teaches } from '../craft';
import { CUTS } from '../day';
import { GROWS, felled, named, offs } from '../felling';
import { alone, stood, type Forest } from '../forest';
import type { Game } from '../game';
import { inkAt } from '../gear';
import { out } from '../loot';
import type { Shards } from '../shards';
import { action } from '../skill';
import { wooded } from '../sources';
import { KINDS } from '../tree';
import { ground, type Tree } from '../valley';

/** How far along a bough from where it is cut a stroke may land, and how much further for a master, in metres. */
const NEAR = { least: 0.14, more: 0.06 };
/** How fast one that is cut off drops at its tip, in radians a second, and goes out from the trunk, in metres a second. */
const TIPS = 0.7;
const OUT = 0.5;
/** How long one lies, and how long it takes to go, in seconds. */
const LIES = 1.4;
const GOES = 1.1;
/** How near a tree with boughs off is drawn so, in metres. */
const DRAWN = 110;
/** How many of its corners a falling one is held up by. */
const POINTS = 36;

const UP = new Vector3(0, 1, 0);

/** Where the look is on a bough: how far off, how far along from where that is cut, in metres, and the middle of the cut. */
export interface Aimed {
	b: Bough;
	far: number;
	wide: number;
	at: Vector3;
	good: boolean;
}

/** Cuts boughs off trees, and has them fall, give what they are worth and grow again. `gone` is what is cut and how long it has to grow. */
export function lopping(game: Game, scene: Scene, forest: Forest, gone: Map<string, number>, chips: Shards) {
	const { camera } = game.stage;
	const kinds = new Map<number, Bough[]>();
	const known = ({ kind }: Tree) => kinds.get(kind) ?? kinds.set(kind, boughs(KINDS[kind])).get(kind)!;
	/** The trees near by that stand without some of their boughs, as they are drawn. */
	const bare = new Map<string, { t: Tree; tree: InstancedMesh; shade: InstancedMesh }>();
	/** The cut that is being made, and in which tree. */
	let hacks: { t: Tree; n: number; done: number; wants: number; flaws: number; from: Vector3 } | null = null;
	let working: Tree | null = null;
	const falling: { mesh: InstancedMesh; stood: Matrix4; fall: Fall; key: string; r: number; flaws: number; t: Tree; dead: boolean; lain: number; laid: boolean }[] = [];

	const cuts = (t: Tree): Hack[] => offs(gone.keys(), named(t)).map((n) => ({ n, deep: 1, from: UP }));
	const all = (t: Tree): Hack[] => [...cuts(t), ...(hacks?.t === t ? [{ n: hacks.n, deep: hacks.done / hacks.wants, from: hacks.from }] : [])];
	/** A tree of one shape without what is cut off it, and with what hangs on yet. */
	function shaped(t: Tree, g: BufferGeometry, trunk?: Trunk): BufferGeometry {
		const on = forest.whole(t.kind)?.on.near;
		const now = all(t);
		return on && (now.length || trunk) ? pruned(g, on, known(t), now, trunk).tree : g;
	}

	function undress(name: string): void {
		const had = bare.get(name);
		if (!had) return;
		scene.remove(had.tree, had.shade);
		had.tree.geometry.dispose();
		had.shade.geometry.dispose();
		bare.delete(name);
	}
	/** Draws a tree as it stands with its boughs off, or leaves it to the forest if none are. */
	function dress(t: Tree): boolean {
		const name = named(t);
		const whole = forest.whole(t.kind);
		undress(name);
		// One that is felled is drawn by who fells it.
		if (gone.has(name)) return false;
		const off = cuts(t);
		if (!off.length || !whole) {
			working === t ? forest.leave(name, true) : forest.stand(name);
			return false;
		}
		const tree = alone(shaped(t, whole.near), forest.stands, t);
		const shade = alone(without(whole.shade, whole.on.shade, new Set(off.map(({ n }) => n))), forest.cuts, t);
		shade.layers.set(CUTS);
		tree.visible = working !== t;
		scene.add(tree, shade);
		bare.set(name, { t, tree, shade });
		forest.leave(name);
		return true;
	}

	const placed = (by: Matrix4, p: Vector3) => p.clone().applyMatrix4(by);

	/** A bough comes off. */
	function severs(t: Tree, b: Bough, from: Vector3, flaws: number, by: Matrix4, lies: boolean): void {
		const key = `${named(t)}#${b.n}`;
		const whole = forest.whole(t.kind);
		if (!whole) return;
		const g = pruned(whole.near, whole.on.near, [b], [{ n: b.n, deep: 1, from }]).off.get(b.n)!;
		const [at, grain] = [g.getAttribute('position'), g.getAttribute('aGrain')];
		for (let i = 0; i < grain.count; i++) grain.setX(i, 0);
		const wood = g.groups[0].count;
		const index = g.index!.array;
		const points = Array.from({ length: POINTS }, (_, k) => placed(by, new Vector3().fromBufferAttribute(at, index[Math.floor(((k + 0.5) / POINTS) * wood)])));
		const fall = new Fall(points);
		const way = placed(by, b.to).sub(placed(by, b.from)).setY(0).normalize();
		if (!lies) fall.spin.crossVectors(way, UP).multiplyScalar(-TIPS);
		fall.speed.copy(way).multiplyScalar(OUT);
		const mesh = alone(g, forest.loose, t);
		mesh.setMatrixAt(0, by);
		scene.add(mesh);
		gone.set(key, GROWS);
		felled.moves.set(key, new Matrix4());
		falling.push({ mesh, stood: by.clone(), fall, key, r: girth(b, t.size), flaws, t, dead: !!KINDS[t.kind].dead, lain: 0, laid: false });
		dress(t);
	}

	function falls(dt: number): void {
		for (const f of [...falling]) {
			const { mesh, fall } = f;
			if (!fall.lies) {
				const hit = fall.update(dt, ground);
				const now = fall.matrix();
				felled.moves.get(f.key)?.copy(now);
				mesh.setMatrixAt(0, now.multiply(f.stood));
				mesh.instanceMatrix.needsUpdate = true;
				if (hit > 2.5) {
					const at = fall.at.clone();
					chips.floor = at.y = ground(at);
					at.y += 0.3;
					chips.burst(at, UP, 7, inkAt(f.dead ? 'crust' : 'cloth'), 0.9);
				}
				continue;
			}
			f.lain += dt;
			if (f.lain < LIES) continue;
			if (!f.laid) {
				f.laid = true;
				const level = game.skills.level('woodcutting');
				const a = action('woodcutting', 'gather-branches');
				const many = bundles(f.r, f.flaws);
				const from = wooded(f.t);
				const what = out(from, Array.from({ length: many }, () => gives(a, level, Math.random)).flat(), a.ref);
				if (!f.dead) what.push(...out(from, gives(action('woodcutting', 'gather-leaves'), level, Math.random), 'gather-leaves'));
				game.drops.spill(fall.at, fall.at.y + 0.2, what);
				learns(game, 'woodcutting', teaches(a, level, !f.flaws) * many);
			}
			const t = Math.min(1, (f.lain - LIES) / GOES);
			// The shader has it go over into the colour of the ground by how far off its reach is.
			const [x, z] = [mesh.instanceMatrix.array[12], mesh.instanceMatrix.array[14]];
			const shows = mesh.geometry.getAttribute('aShows');
			shows.setZ(0, Math.max(Math.abs(x - camera.position.x), Math.abs(z - camera.position.z)) + 60 * (1 - t) + 0.01);
			shows.needsUpdate = true;
			if (t < 1) continue;
			scene.remove(mesh);
			mesh.geometry.dispose();
			felled.moves.delete(f.key);
			falling.splice(falling.indexOf(f), 1);
		}
	}

	return {
		shaped,
		known,
		/** Whether any of a tree's boughs are off. */
		off: (t: Tree) => cuts(t).length > 0,

		/** The tree that is drawn by the axe's own system from now on, or none. */
		works(t: Tree | null): void {
			const was = working;
			working = t;
			hacks = null;
			for (const tree of [was, t]) {
				const had = tree && bare.get(named(tree));
				if (had) had.tree.visible = tree !== working;
			}
		},

		/** Leaves a tree to who fells it. */
		undress: (t: Tree) => undress(named(t)),
		/** Forgets the boughs of a tree that is all cut up or grown again. */
		clear(t: Tree): void {
			const name = named(t);
			undress(name);
			for (const n of offs(gone.keys(), name)) gone.delete(`${name}#${n}`);
		},

		/** What the look is on of a tree's boughs. */
		aim(t: Tree, look: Vector3, reach: number, easy: number, by = stood(t)): Aimed | null {
			const eye = camera.position;
			const off = new Set(cuts(t).map(({ n }) => n));
			let best: Aimed | null = null;
			for (const b of known(t)) {
				if (off.has(b.n)) continue;
				const [from, to] = [placed(by, b.from), placed(by, b.to)];
				const m = meets(eye, look, from, to);
				if (!m) continue;
				const r = (b.thick[0] + (b.thick[1] - b.thick[0]) * m.along) * t.size;
				if (m.off > r * 1.1) continue;
				const far = m.far - Math.sqrt(Math.max(0, r * r - m.off * m.off));
				if (far < 0 || far > reach || (best && best.far < far)) continue;
				const wide = (m.along - b.cut) * from.distanceTo(to);
				best = { b, far, wide, at: from.lerp(to, b.cut), good: Math.abs(wide) < NEAR.least + NEAR.more * easy };
			}
			return best;
		},

		/** A stroke lands on a bough. Says what came of it; the tree is to be drawn anew. */
		strike(t: Tree, { b, at, good }: Aimed, by = stood(t), lies = false): 'wide' | 'cuts' | 'falls' {
			if (hacks?.t !== t || hacks.n !== b.n) hacks = { t, n: b.n, done: 0, wants: chops(girth(b, t.size)), flaws: 0, from: camera.position.clone().sub(at).applyQuaternion(new Quaternion().setFromRotationMatrix(new Matrix4().extractRotation(by)).invert()).normalize() };
			if (!good) {
				hacks.flaws++;
				return 'wide';
			}
			if (++hacks.done < hacks.wants) return 'cuts';
			const { from, flaws } = hacks;
			hacks = null;
			severs(t, b, from, flaws, by, lies);
			return 'falls';
		},

		/** One has grown again. */
		grown: (t: Tree) => void dress(t),

		update(dt: number, byName: ReadonlyMap<string, Tree>): void {
			falls(dt);
			for (const [name, { t }] of bare)
				if (Math.hypot(t.x - game.feet.x, t.z - game.feet.z) > DRAWN + 20 && working !== t) {
					undress(name);
					forest.stand(name);
				}
			// Those that a save or a walk brought in sight, one at a time.
			for (const key of gone.keys()) {
				const [name, n] = key.split('#');
				if (!n || bare.has(name) || gone.has(name)) continue;
				const t = byName.get(name);
				if (t && working !== t && forest.whole(t.kind) && Math.hypot(t.x - game.feet.x, t.z - game.feet.z) < DRAWN && dress(t)) return;
			}
		},
	};
}

export type Lopping = ReturnType<typeof lopping>;
