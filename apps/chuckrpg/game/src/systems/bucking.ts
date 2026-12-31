import { Matrix4, Quaternion, Vector3, type BufferGeometry, type InstancedMesh, type Object3D, type Scene } from 'three';
import { chops, meets, middling, spine, type Spine } from '../bough';
import { gives, learns, teaches } from '../craft';
import { CUTS } from '../day';
import { ends, named, type Lain } from '../felling';
import { alone, stood, type Forest } from '../forest';
import type { Game } from '../game';
import { out } from '../loot';
import { action, type Action } from '../skill';
import { wooded } from '../sources';
import { takes } from '../tally';
import { KINDS } from '../tree';
import { ground, type Tree } from '../valley';
import { words } from '../words';
import type { Aimed, Lopping } from './lopping';

/** How far along a trunk from where a log ends a stroke may land, and how much further for a master, in metres. */
const NEAR = { least: 0.15, more: 0.07 };
/** How far short of a trunk's top its last log ends, as a share of it, and the same of a pine, which comes to a point. */
const ENDS = { tree: 0.96, pine: 0.8 };
/** How long what is left takes to go once all logs are cut, in seconds. */
const GOES = 1.1;
/** How near one is drawn, in metres. */
const DRAWN = 110;
/** How wide the player is to it, how high they step over it, and how high over them it no longer stops them, in metres. */
const GIRTH = 0.28;
const STEPS = 0.35;
const UNDER = 1.5;

/** Where the look is on a trunk that lies: how far off, whether that is where it is to be cut, and the middle of the cut. */
export interface Trunked {
	far: number;
	good: boolean;
	at: Vector3;
	r: number;
}
interface Lying {
	t: Tree;
	name: string;
	a: Action;
	lain: Lain;
	line: Spine[];
	/** How high up the trunk its first log begins, and where each ends, in metres for a tree of size 1. */
	low: number;
	ends: number[];
	by: Matrix4;
	base: BufferGeometry;
	/** Of what it was felled, drawn until its trunk is first cut. */
	butt: { all: Object3D[]; drop: () => void } | null;
	tree: InstancedMesh | null;
	shade: InstancedMesh | null;
	cut: { done: number; wants: number; from: Vector3 } | null;
	goes: number | null;
}
/** What of a felled tree its feller knows. */
export type Felled = Pick<Lying, 't' | 'a' | 'lain' | 'by' | 'base' | 'butt'> & { cut: number };

/** Keeps the trees that lie where they fell until they are cut up: their boughs by `lop`, and their trunks here, log by log from the foot. */
export function bucking(game: Game, scene: Scene, forest: Forest, gone: Map<string, number>, lop: Lopping) {
	const { camera } = game.stage;
	const { feet, pack, skills } = game;
	const all = new Map<string, Lying>();
	const local = (l: Lying) => camera.position.clone().sub(middle(l, next(l)).at).applyQuaternion(new Quaternion().setFromRotationMatrix(new Matrix4().extractRotation(l.by)).invert()).normalize();
	const low = ({ lain, low: first, ends: e }: Lying) => (lain.cut ? e[lain.cut - 1] : first);
	const next = ({ lain, ends: e }: Lying) => e[Math.min(lain.cut, e.length - 1)];
	const middle = ({ line, by, t }: Lying, h: number) => {
		const { at, r } = middling(line, h);
		return { at: at.applyMatrix4(by), r: r * t.size };
	};

	function undraw(l: Lying): void {
		if (!l.tree) return;
		scene.remove(l.tree, l.shade!);
		l.tree.geometry.dispose();
		l.shade!.geometry.dispose();
		l.tree = l.shade = null;
	}
	function unbutt(l: Lying): void {
		l.butt?.drop();
		l.butt = null;
	}
	function draw(l: Lying): void {
		undraw(l);
		const { cut } = l;
		const now = lop.shaped(l.t, l.base, l.butt ? undefined : { line: l.line, low: low(l), cut: cut && { h: next(l), deep: cut.done / cut.wants, from: cut.from } });
		const g = now === l.base ? now.clone() : now;
		// What lies does not sway.
		const grain = g.getAttribute('aGrain').clone();
		for (let i = 0; i < grain.count; i++) grain.setX(i, 0);
		g.setAttribute('aGrain', grain);
		l.tree = alone(g, forest.loose, l.t);
		l.shade = alone(g.clone(), forest.cuts, l.t);
		l.shade.layers.set(CUTS);
		for (const m of [l.tree, l.shade]) m.setMatrixAt(0, l.by);
		scene.add(l.tree, l.shade);
	}
	function put(l: Lying): void {
		undraw(l);
		unbutt(l);
		all.delete(l.name);
	}

	/** One log is cut through: what it gives, and a bundle for each bough that was left on it. */
	function logged(l: Lying): void {
		const { t, a, lain, name } = l;
		const [from, to] = [low(l), next(l)];
		const at = middle(l, (from + to) / 2).at;
		const level = skills.level('woodcutting');
		const tree = wooded(t);
		const what = out(tree, gives(a, level, Math.random), a.ref);
		const more = (ref: 'gather-branches' | 'gather-leaves' | 'strip-bark') => out(tree, gives(action('woodcutting', ref), level, Math.random), ref);
		for (const b of lop.known(t)) {
			const key = `${name}#${b.n}`;
			if (gone.has(key) || b.from.y > to) continue;
			gone.set(key, gone.get(name) ?? 1);
			what.push(...more('gather-branches'));
		}
		game.drops.spill(at, Math.max(at.y, ground(at)) + 0.25, what);
		takes(tree, () => learns(game, 'woodcutting', teaches(a, level, !lain.flaws)), a.ref);
		lain.cut++;
		l.cut = null;
		if (lain.cut < lain.many) return;
		l.goes = 0;
		const left = KINDS[t.kind].dead ? [] : (['gather-branches', 'gather-leaves', 'strip-bark'] as const).flatMap(more);
		const top = middle(l, to).at;
		if (left.length) game.drops.spill(top, Math.max(top.y, ground(top)) + 0.25, left);
		pack.news.push(words('news.fell_done'));
	}

	return {
		/** Whether there is anything of a felled tree to cut yet. */
		has: (name: string) => all.has(name),
		at: (name: string) => all.get(name) ?? null,
		keeps: (): Record<string, Lain> => Object.fromEntries([...all.values()].filter((l) => l.goes === null).map((l) => [l.name, l.lain])),

		/** Has a tree lie as it fell. */
		lay({ t, a, lain, by, base, butt, cut }: Felled): void {
			const line = spine(KINDS[t.kind]);
			const top = line[line.length - 1].at.y * (KINDS[t.kind].build === 'pine' ? ENDS.pine : ENDS.tree);
			const l: Lying = { t, name: named(t), a, lain, line, low: cut / t.size, ends: ends(cut / t.size, top, lain.many), by, base, butt, tree: null, shade: null, cut: null, goes: null };
			all.set(l.name, l);
			draw(l);
		},

		/** The tree that lies nearest under the look, and what of it that is on: a bough, or its trunk. */
		aim(look: Vector3, reach: number, easy: (a: Action) => number): { l: Lying; bough: Aimed | null; trunk: Trunked | null } | null {
			let best: { l: Lying; bough: Aimed | null; trunk: Trunked | null } | null = null;
			let least = Infinity;
			for (const l of all.values()) {
				if (l.goes !== null || Math.hypot(l.t.x - feet.x, l.t.z - feet.z) > 30) continue;
				const e = easy(l.a);
				const bough = lop.aim(l.t, look, reach, e, l.by);
				let trunk: Trunked | null = null;
				const from = low(l);
				const hs = [from, ...l.line.map(({ at }) => at.y).filter((y) => y > from)];
				for (let k = 0; k + 1 < hs.length; k++) {
					const [p, q] = [middle(l, hs[k]), middle(l, hs[k + 1])];
					const m = meets(camera.position, look, p.at, q.at);
					if (!m) continue;
					const r = p.r + (q.r - p.r) * m.along;
					const far = m.far - Math.sqrt(Math.max(0, r * r - m.off * m.off));
					if (m.off > r * 1.05 || far < 0 || far > reach || (trunk && trunk.far < far)) continue;
					const cut = middle(l, next(l));
					trunk = { far, at: cut.at, r: cut.r, good: Math.abs(hs[k] + (hs[k + 1] - hs[k]) * m.along - next(l)) * l.t.size < NEAR.least + NEAR.more * e };
				}
				const on = trunk && bough ? (trunk.far <= bough.far ? { bough: null, trunk } : { bough, trunk: null }) : { bough, trunk };
				const far = (on.trunk ?? on.bough)?.far ?? Infinity;
				if (far < least) [best, least] = [{ l, ...on }, far];
			}
			return best;
		},

		/** Where one is to be cut next, if that is within so far of the eye. */
		mark(l: Lying, within: number): { at: Vector3; r: number } | null {
			if (l.goes !== null || !all.has(l.name)) return null;
			const m = middle(l, next(l));
			return m.at.distanceTo(camera.position) < within ? m : null;
		},

		/** How far the player is from what is left of one. */
		far(l: Lying): number {
			return Math.min(...[low(l), ...l.ends.slice(l.lain.cut)].map((h) => middle(l, h).at).map(({ x, z }) => Math.hypot(x - feet.x, z - feet.z)));
		},

		/** A stroke lands on one. */
		strike(l: Lying, { bough, trunk }: { bough: Aimed | null; trunk: Trunked | null }): 'wide' | 'cuts' | 'falls' {
			if (bough) {
				const how = lop.strike(l.t, bough, l.by, true);
				if (how !== 'wide') draw(l);
				return how;
			}
			if (!trunk?.good) return 'wide';
			unbutt(l);
			l.cut ??= { done: 0, wants: chops(trunk.r), from: local(l) };
			const through = ++l.cut.done >= l.cut.wants;
			if (through) logged(l);
			draw(l);
			return through ? 'falls' : 'cuts';
		},

		/** Forgets one that has grown again, or goes out of sight. */
		leave(name: string): void {
			const l = all.get(name);
			if (l) put(l);
		},

		update(dt: number): void {
			for (const l of [...all.values()]) {
				if (l.goes !== null) {
					l.goes += dt;
					const k = Math.min(1, l.goes / GOES);
					const { array } = l.tree!.instanceMatrix;
					const shows = l.tree!.geometry.getAttribute('aShows');
					shows.setZ(0, Math.max(Math.abs(array[12] - camera.position.x), Math.abs(array[14] - camera.position.z)) + 60 * (1 - k) + 0.01);
					shows.needsUpdate = true;
					if (k < 1) continue;
					put(l);
					lop.clear(l.t);
					continue;
				}
				const off = Math.hypot(l.t.x - feet.x, l.t.z - feet.z);
				if (l.tree && off > DRAWN + 20) undraw(l);
				else if (!l.tree && off < DRAWN) draw(l);
				if (off < 30 && !game.rides) blocks(l);
			}
		},
	};

	/** Keeps the player out of a trunk that lies, but not from under or over it. */
	function blocks(l: Lying): void {
		const hs = [low(l), ...l.ends.slice(l.lain.cut)];
		for (let k = 0; k + 1 < hs.length; k++) {
			const [p, q] = [middle(l, hs[k]), middle(l, hs[k + 1])];
			const [dx, dz] = [q.at.x - p.at.x, q.at.z - p.at.z];
			const t = Math.max(0, Math.min(1, ((feet.x - p.at.x) * dx + (feet.z - p.at.z) * dz) / Math.max(1e-6, dx * dx + dz * dz)));
			const r = p.r + (q.r - p.r) * t;
			const y = p.at.y + (q.at.y - p.at.y) * t;
			if (y + r < feet.y + STEPS || y - r > feet.y + UNDER) continue;
			const [x, z] = [feet.x - p.at.x - dx * t, feet.z - p.at.z - dz * t];
			const [far, clear] = [Math.hypot(x, z), r + GIRTH];
			if (far >= clear) continue;
			// Right on its middle there is no way out but to a side.
			const [nx, nz] = far > 1e-3 ? [x / far, z / far] : [-dz / Math.hypot(dx, dz), dx / Math.hypot(dx, dz)];
			feet.x += nx * (clear - far);
			feet.z += nz * (clear - far);
		}
	}
}
export type Bucking = ReturnType<typeof bucking>;
export type { Lying };
