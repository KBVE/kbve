import { BufferGeometry, CylinderGeometry, Matrix4, Mesh, Object3D, Vector3, type InstancedMesh, type Scene } from 'three';
import { girth } from '../bough';
import { along, asked, calm, choices, ease, free, pays, spends, trade } from '../craft';
import { AXE, INKED, axe, inkAt, inks, part, tube, box, whole, type Ink } from '../gear';
import { BACK, CUT, FELLS, Felling, GROWS, TWIGS, bends, felled, felling, growing, grown, lain, logs, named, over, picked, sided, snaps, strokes, topples, type Lain, type Stroke } from '../felling';
import { alone, stood, type Forest } from '../forest';
import type { Game, System } from '../game';
import { blend, wielding, type Aim } from '../moves';
import { surface } from '../psx';
import { TILES } from '../room';
import { Shards } from '../shards';
import { action, type Action } from '../skill';
import { wooded } from '../sources';
import { takes } from '../tally';
import { Tooled, bender, lands, swung } from '../tooled';
import { KINDS, bole } from '../tree';
import { FINE, carved, type Foot } from '../trunk';
import { STUMPS, ground, woods, type Tree } from '../valley';
import { dents } from '../vein';
import { gloss, words } from '../words';
import { bucking, type Lying } from './bucking';
import { lopping, type Aimed } from './lopping';

/** How near the eye a trunk is cut and a twig is reached, how far off the player can go before the axe is put away, and how far before a felled tree may stand again, in metres. */
const REACH = 1.9;
const LEAVES = 4;
const UNSEEN = 70;
/** How near a stump is drawn, in metres. */
const DRAWN = 130;
/** How long each part of a stroke takes, in seconds. */
const TAKES = { raise: 0.3, blow: 0.11, stay: 0.14, back: 0.3 };
/** How far back about the shoulder the axe is swung, and how far the axe sticks out of true after a stroke that went wrong, in radians. */
const SWINGS = 1.25;
const THROWN = 0.3;
/** How far a stroke tips the view, in radians, and how quickly it is level again, per second. */
const JARS = { good: 0.008, bad: 0.02 };
const STEADIES = 14;
/** The axe held before the chest, and over the shoulder. */
const READY = wielding([0.27, -0.3, -0.42], [0.02, 0.62, -0.5], [-0.75, -0.1, -0.5]);
const SLUNG = wielding([0.2, 0.1, 0.02], [-0.25, 0.55, 0.8], [0, 1, 0]);
/** A hand down out of sight, out to a twig, and drawn back with it bent. */
const LOW = wielding([0.2, -0.6, -0.2], [0, 1, 0], [0, 0, -1]);
const OUT = wielding([0.12, -0.16, -0.5], [-0.35, 0.8, -0.5], [-0.3, 0, -1]);
const BENT = wielding([0.2, -0.24, -0.3], [-0.75, 0.55, 0.25], [-0.3, 0, -1]);
/** How long the twig in the hand is, in metres. */
const TWIG = 0.6;
/** How high the leaves are cleared before a tree is cut, in metres. */
const CLEARS = 2.5;
/** How far a tree cut from behind rocks at most, in radians. */
const ROCKS = 0.014;
/** How near a trunk that lies its mark is seen, in metres. */
const SEEN = 4;
/** What a tree that comes down on someone does to them. */
const CRUSHES = 35;

const UP = new Vector3(0, 1, 0);

/** What stands on the cut, without the leaves that hang before it: whoever fells a tree clears those first. */
function cleared(g: BufferGeometry, size: number): BufferGeometry {
	const [leaves] = g.groups.filter((p) => p.materialIndex === 1);
	if (!leaves) return g;
	const [index, at] = [g.index!.array, g.getAttribute('position')];
	const kept = Array.from(index.slice(0, leaves.start));
	for (let i = leaves.start; i < leaves.start + leaves.count; i += 3) {
		const three = [index[i], index[i + 1], index[i + 2]];
		if (Math.min(...three.map((k) => at.getY(k))) * size > CLEARS) kept.push(...three);
	}
	const top = new BufferGeometry();
	for (const [name, a] of Object.entries(g.attributes)) top.setAttribute(name, a);
	top.setIndex(kept);
	top.addGroup(0, leaves.start, 0);
	top.addGroup(leaves.start, kept.length - leaves.start, 1);
	return top;
}

/** A tree that is drawn in parts: what is cut of it, and what stands on that. */
interface Cutting {
	t: Tree;
	a: Action;
	work: Felling;
	foot: Foot;
	/** How high it is cut over its foot, in metres, and the way it is to fall once the first stroke has said, of length 1. */
	cut: number;
	face: Vector3 | null;
	roots: InstancedMesh;
	crown: InstancedMesh;
	/** Whether its shape is this tree's alone, and no other's once it is gone. */
	own: boolean;
	low: { bark: InstancedMesh; wood: Mesh };
	high: { bark: InstancedMesh; wood: Mesh };
	/** While it comes down: which way, how far over it is, how fast it goes and how far it can. */
	falls: { way: Vector3; at: number; pace: number; flat: number } | null;
}

/** The felling axe and the trees it fells, and the bushes that give branches and leaves to a bare hand. */
export function woodcutting(game: Game, scene: Scene, forest: Forest): System {
	const { feet, me, pack, skills, stage } = game;
	const { camera } = stage;
	const { right } = game.hands;
	const t = trade();
	game.trades.push(t);
	const pale = surface({ map: inks(), smooth: true });
	const chips = new Shards(inks(), INKED);
	const bits = new Shards(game.stuff.uniforms.map.value, TILES);
	const mark = new Mesh(part(box(0.05, 0.012, 0.012), 'linen'), surface({ map: inks(), smooth: true, glow: 0.8 }));
	mark.visible = false;
	scene.add(chips.mesh, bits.mesh, mark);
	const held = surface({ map: inks(), smooth: true, place: camera.matrixWorld });
	const inHand = (g: BufferGeometry, y: number) => {
		const mesh = new Mesh(g, held);
		mesh.position.y = y;
		mesh.visible = mesh.frustumCulled = false;
		mesh.renderOrder = -2;
		right.grip.add(mesh);
		return mesh;
	};
	const tool = inHand(axe(), -AXE.held);
	const twig = inHand(part(new CylinderGeometry(0.003, 0.008, TWIG, 5, 6), 'hide', [0, TWIG / 2 - 0.12, 0]), 0);
	const green = new Mesh(whole(Array.from({ length: 13 }, (_, i) => part(new CylinderGeometry(0.5, 0.5, 0.05, 4), 'linen', [(i % 2 ? 1 : -1) * 0.024, 0.09 + i * 0.03, 0.01 * ((i % 3) - 1)], [1.2 + (i % 3) * 0.25, i * 0.7, i % 2 ? 0.7 : -0.7], [0.034, 0.04, 0.062]))), surface({ map: inks(), smooth: true, tint: 0x86a83c, place: camera.matrixWorld }));
	green.frustumCulled = false;
	green.renderOrder = -2;
	twig.add(green);
	const bows = [twig, green].map((m) => bender(m, TWIG - 0.12, 0, 0.3));
	const edge = new Object3D();
	edge.position.set(0, AXE.head, -AXE.edge);
	tool.add(edge);
	game.later.push(tool, twig, mark, chips.mesh, bits.mesh);
	const chop = new Tooled(game, tool, () => right.aim(READY), SLUNG);
	const pluck = new Tooled(game, new Object3D(), () => bent(bough?.bent ?? 0), LOW);

	/** What is felled or picked over, and how long it has yet to grow, in seconds; and the stumps that are drawn. */
	const gone = grown(game.resumes?.outside?.trees);
	felled.gone = gone;
	felled.moves.clear();
	const lop = lopping(game, scene, forest, gone, chips);
	const buck = bucking(game, scene, forest, gone, lop);
	/** Those of a save that lie, until they are drawn. */
	const waits = lain(game.resumes?.outside?.lain, gone);
	/** The tree that lies and is being cut up. */
	let lying: Lying | null = null;
	const stumps = new Map<string, { t: Tree; middle: Vector3; r: number; all: Object3D[] }>();
	game.keeps.push((save) => {
		save.outside!.trees = growing(gone);
		save.outside!.lain = { ...Object.fromEntries(waits), ...buck.keeps() };
	});
	let all: Tree[] | null = null;
	const byName = new Map<string, Tree>();
	let near: Tree[] = [];
	const looked = new Vector3(Infinity, 0, 0);
	const wide = KINDS.map(bole);
	const bush = (tree: Tree) => KINDS[tree.kind].build === 'bush';

	let job: Cutting | null = null;
	let swings = false;
	/** The bush the hand is in, how many of its twigs are left, and how far the one in the hand is bent, or null. */
	let bough: { t: Tree; left: number; bent: number | null } | null = null;
	/** Of the stump where logs are packed, once that is asked. */
	let packs: Vector3 | null = null;
	let jarred = 0;
	const look = new Vector3();

	/** Where a trunk is looked at: how high, and the way out from its middle there. */
	function met(x: number, z: number, r: number, low: number, high: number): Vector3 | null {
		const { x: ex, y: ey, z: ez } = camera.position;
		const [dx, dz] = [ex - x, ez - z];
		const [a, b, c] = [look.x ** 2 + look.z ** 2, dx * look.x + dz * look.z, dx * dx + dz * dz - r * r];
		const under = b * b - a * c;
		if (under < 0 || a < 1e-4) return null;
		const far = (-b - Math.sqrt(under)) / a;
		const y = ey + look.y * far;
		return far < 0 || far > REACH || y < low || y > high ? null : new Vector3(ex + look.x * far, y, ez + look.z * far);
	}

	/** Whether the look is on something round a place, near enough to touch. */
	function touched(at: Vector3, r: number): boolean {
		const to = at.clone().sub(camera.position);
		const far = to.dot(look);
		return far > 0 && Math.hypot(to.x, to.z) < REACH + r * 0.5 && to.addScaledVector(look, -far).length() < r;
	}

	function aimed(): { t: Tree; stump: boolean } | null {
		for (const tree of near) {
			if (bush(tree)) continue;
			const stump = stumps.get(named(tree));
			if (stump) {
				if (touched(stump.middle, stump.r + 0.12)) return { t: tree, stump: true };
			} else if (!gone.has(named(tree)) && met(tree.x, tree.z, wide[tree.kind] * tree.size * 0.64, tree.y - 0.3, tree.y + 2.4)) return { t: tree, stump: false };
		}
		const b = near.find((tree) => bush(tree) && !gone.has(named(tree)) && touched(new Vector3(tree.x, tree.y + 1.1 * tree.size, tree.z), 0.75 * tree.size));
		return b ? { t: b, stump: false } : null;
	}

	/** The foot of a tree in metres, as the ground there has it stand, not turned. */
	function footed(tree: Tree): { foot: Foot; cut: number } | null {
		const apart = forest.apart(tree.kind);
		if (!apart) return null;
		const { size, yaw, x, y, z } = tree;
		const last = apart.rings.length - 1;
		const top = Math.min(...apart.rings[last].map(({ at }) => at.y)) * size;
		const rings = apart.rings.map((ring) =>
			ring.map((c) => {
				const at = c.at.clone().multiplyScalar(size);
				const out = at.clone().applyAxisAngle(UP, yaw);
				const t = Math.max(0, Math.min(1, (at.y - 0.3) / (Math.min(1.6, top - 0.05) - 0.3)));
				at.y += (ground({ x: x + out.x, z: z + out.z }) - y) * (1 - t * t * (3 - 2 * t));
				return { ...c, at };
			}),
		);
		const cut = Math.min(CUT, top - FINE - 0.06);
		const n = Math.max(0, rings.findIndex((r) => r[0].at.y > cut) - 1);
		const mean = (r: Foot['rings'][number]) => r.slice(1).reduce((s, c) => s.add(c.at), new Vector3()).divideScalar(r.length - 1);
		const [a, b] = [mean(rings[n]), mean(rings[n + 1])];
		const s = (cut - a.y) / (b.y - a.y);
		const middle = a.lerp(b, s).setY(cut);
		const wide = (r: Foot['rings'][number]) => r.slice(1).reduce((sum, c, _, all) => sum + Math.hypot(c.at.x - middle.x, c.at.z - middle.z) / all.length, 0);
		return { foot: { rings, middle, r: wide(rings[n]) * (1 - s) + wide(rings[n + 1]) * s }, cut };
	}

	const local = (tree: Tree, way: Vector3) => way.clone().applyAxisAngle(UP, -tree.yaw);
	/** The heart of the cut as it stands in the valley. */
	const heart = ({ t: tree, foot }: Pick<Cutting, 't' | 'foot'>) => foot.middle.clone().applyAxisAngle(UP, tree.yaw).add(new Vector3(tree.x, tree.y, tree.z));

	function pieces(tree: Tree, foot: Foot, cut: number, face: Vector3, work: Felling): Pick<Cutting, 'low' | 'high'> {
		const { low, high } = carved(foot, local(tree, face), cut, work);
		const made = ({ bark, wood }: typeof low) => {
			const mesh = new Mesh(wood, pale);
			mesh.matrixAutoUpdate = false;
			mesh.matrix.makeRotationY(tree.yaw).setPosition(tree.x, tree.y, tree.z);
			mesh.frustumCulled = false;
			return { bark: alone(bark.scale(1 / tree.size, 1 / tree.size, 1 / tree.size), forest.loose[0], tree), wood: mesh };
		};
		return { low: made(low), high: made(high) };
	}

	/** Draws the foot of the tree anew as it is cut now. */
	function recut(): void {
		if (!job) return;
		drop([job.low, job.high]);
		Object.assign(job, pieces(job.t, job.foot, job.cut, job.face ?? new Vector3(1, 0, 0), job.work));
		scene.add(job.low.bark, job.low.wood, job.high.bark, job.high.wood);
	}
	const drop = (all: Cutting['low'][]) => {
		for (const { bark, wood } of all) {
			scene.remove(bark, wood);
			bark.geometry.dispose();
			wood.geometry.dispose();
		}
	};

	function begin(tree: Tree): void {
		const a = felling(tree);
		const level = skills.level('woodcutting');
		if (level < a.required_level) return void pack.news.push(words('news.fell_low', { level: a.required_level }));
		if (!pack.tool(FELLS)) return void pack.news.push(words('news.no_axe'));
		lying = null;
		if (job && job.t !== tree) heals();
		if (!job) {
			const at = footed(tree);
			const apart = forest.apart(tree.kind);
			if (!at || !apart) return;
			const work = new Felling(strokes(a, at.foot.r), ease(a, level));
			const blank = {} as Cutting['low'];
			job = { t: tree, a, work, ...at, face: null, low: blank, high: blank, roots: alone(apart.roots, forest.stands[0], tree), ...crowned(tree, apart.crown), falls: null };
			scene.add(job.roots, job.crown);
			lop.works(tree);
			Object.assign(job, pieces(tree, at.foot, at.cut, new Vector3(1, 0, 0), work));
			scene.add(job.low.bark, job.low.wood, job.high.bark, job.high.wood);
			forest.leave(named(tree), !lop.off(tree));
		}
		swings = false;
		chop.take();
	}

	/** One that was not cut through is left to heal. */
	function heals(): void {
		if (!job) return;
		drop([job.low, job.high]);
		scene.remove(job.roots, job.crown);
		if (job.own) job.crown.geometry.dispose();
		if (!lop.off(job.t)) forest.stand(named(job.t));
		lop.works(null);
		job = null;
	}

	function crowned(tree: Tree, g: BufferGeometry): Pick<Cutting, 'crown' | 'own'> {
		const top = cleared(g, tree.size);
		const now = lop.shaped(tree, top);
		return { crown: alone(now, forest.loose, tree), own: now !== top };
	}
	/** Draws what stands on the cut anew, as its boughs are cut now. */
	function recrown(): void {
		const apart = job && forest.apart(job.t.kind);
		if (!job || !apart) return;
		scene.remove(job.crown);
		if (job.own) job.crown.geometry.dispose();
		Object.assign(job, crowned(job.t, apart.crown));
		scene.add(job.crown);
	}

	/** The bough the look is on, if that is nearer than the trunk. One is not cut off a tree that rocks. */
	function limbed(s: ReturnType<typeof spot>): Aimed | null {
		if (!job || job.falls || job.work.back) return null;
		const b = lop.aim(job.t, look, REACH + 0.25, job.work.easy);
		return b && (!s || b.far < s.there.distanceTo(camera.position)) ? b : null;
	}

	/** Where on the trunk being cut the look is: how high over the heart of the cut, how far round from the notch, and on which side. */
	function spot(): { there: Vector3; h: number; round: number; side: 'face' | 'back' | 'aside' } | null {
		if (!job || job.falls) return null;
		const mid = heart(job);
		const there = met(mid.x, mid.z, job.foot.r, job.t.y - 0.1, job.t.y + 2.2);
		if (!there) return null;
		const [x, z] = [there.x - mid.x, there.z - mid.z];
		const h = there.y - mid.y;
		if (!job.face) return { there, h, round: 0, side: 'face' };
		const { face } = job;
		return { there, h, round: Math.atan2(-x * face.z + z * face.x, x * face.x + z * face.z), side: sided(face.x, face.z, x, z) };
	}

	function strike(): void {
		if (!chop.ready || swings) return;
		const s = spot();
		const b = limbed(s);
		if (s || b) return swing(b?.far ?? s!.there.distanceTo(camera.position), b || s!.side === 'back' ? 0 : s!.h > 0 ? -0.55 : 0.55, () => (b ? lopped(b) : landed(s!)));
		const on = lying && down();
		if (!on) return;
		lying = on.l;
		swing((on.trunk ?? on.bough)!.far, on.trunk ? -0.8 : -0.3, () => bucked(on));
	}
	/** What the look is on of the trees that lie. */
	const down = () => buck.aim(look, REACH + 0.25, (a) => ease(a, skills.level('woodcutting')));

	/** Swings the axe at what is `far` before the eye, coming `down` or up to it. */
	function swing(far: number, down: number, does: () => boolean): void {
		const blow = lands(game, edge, new Vector3(0, 0, -far), new Vector3(-0.42, 0.12 - down * 0.25, -0.85), new Vector3(-0.8, down, -0.25), AXE.head - AXE.held);
		swings = true;
		let good = true;
		chop.does(
			[
				{ long: TAKES.raise, to: () => swung(blow, SWINGS, 0.25) },
				{ long: TAKES.blow / 2, to: () => swung(blow, SWINGS / 2, 0.1) },
				{ long: TAKES.blow / 2, to: () => blow.aim, does: () => void (good = does()) },
				{ long: TAKES.stay, to: () => (good ? blow.aim : swung(blow, THROWN)), does: () => void (swings = false) },
			],
			TAKES.back,
		);
	}

	const SAYS: Partial<Record<Stroke, 'news.fell_sticks' | 'news.fell_wide' | 'news.fell_deep' | 'news.fell_pinched'>> = { sticks: 'news.fell_sticks', wide: 'news.fell_wide', deep: 'news.fell_deep', pinched: 'news.fell_pinched' };
	/** The axe goes into wood: jars the view, throws chips and wears. Returns whether it is whole yet. */
	function bites(tree: Tree, a: Action, there: Vector3, out: Vector3, good: boolean): boolean {
		const tilt = good ? JARS.good : JARS.bad;
		me.pitch -= tilt;
		jarred += tilt;
		chips.floor = bits.floor = ground(feet);
		chips.burst(there, out, good ? 9 : 2, inkAt(good ? 'crumb' : 'hide'), 0.55);
		chips.burst(there, out, 3, inkAt('hide'), 0.4);
		felled.struck.add(named(tree));
		const laid = pack.tool(FELLS);
		const much = dents(a, skills.level('woodcutting'), good);
		return !laid || pack.dent(laid, Math.floor(much) + (Math.random() < much % 1 ? 1 : 0));
	}

	/** A stroke comes home on a bough. */
	function lopped(b: Aimed): boolean {
		if (!job || job.falls) return false;
		const how = lop.strike(job.t, b);
		const there = camera.position.clone().addScaledVector(look, b.far);
		const left = bites(job.t, job.a, there, look.clone().negate(), how !== 'wide');
		if (how !== 'cuts') pack.news.push(words(how === 'wide' ? 'news.fell_wide' : 'news.bough_falls'));
		if (how !== 'wide') recrown();
		if (!left) chop.put();
		return how !== 'wide';
	}

	/** A stroke comes home on a tree that lies. */
	function bucked(on: NonNullable<ReturnType<typeof down>>): boolean {
		const how = buck.strike(on.l, on);
		const there = camera.position.clone().addScaledVector(look, (on.trunk ?? on.bough)!.far);
		const left = bites(on.l.t, on.l.a, there, look.clone().negate(), how !== 'wide');
		if (how === 'wide') pack.news.push(words('news.fell_wide'));
		if (!left || !buck.has(on.l.name) || on.l.goes !== null) chop.put();
		return how !== 'wide';
	}

	/** A stroke comes home. Returns whether it did any good. */
	function landed({ there, h, round, side }: NonNullable<ReturnType<typeof spot>>): boolean {
		if (!job || job.falls) return false;
		const { a, t: tree, work } = job;
		const mid = heart(job);
		const out = new Vector3(there.x - mid.x, 0, there.z - mid.z).normalize();
		if (!job.face) job.face = new Vector3(camera.position.x - mid.x, 0, camera.position.z - mid.z).normalize();
		const notched = work.notched;
		const how = work.strike(side, h, round);
		const says = SAYS[how];
		const good = !says;
		const left = bites(tree, a, there, out, good);
		if (says) pack.news.push(words(says));
		else if (!notched && work.notched) pack.news.push(words('news.fell_notched'));
		else if (how === 'falls') pack.news.push(words('news.fell_falls'));
		recut();
		if (how === 'falls') {
			const by = work.twists(tree.own < 0.5 ? -1 : 1);
			const way = job.face.clone().applyAxisAngle(UP, by);
			let flat = 2;
			for (let k = 2; k <= 9; k++) {
				const rise = ground({ x: mid.x + way.x * k, z: mid.z + way.z * k }) + job.foot.r * 0.9 - mid.y;
				flat = Math.min(flat, Math.acos(Math.max(-0.9, Math.min(0.9, rise / k))));
			}
			job.falls = { way, at: 0.02, pace: 0, flat };
			gone.set(named(tree), GROWS);
			STUMPS.add(`${tree.x},${tree.z}`);
			felled.moves.set(named(tree), new Matrix4());
			lop.works(null);
			lop.undress(tree);
			forest.leave(named(tree));
		}
		if (!left) chop.put();
		return good;
	}

	/** The wood a tree is left to turn on, whose notch is toward `face`. */
	const hinged = (c: Pick<Cutting, 't' | 'foot'>, face: Vector3) => heart(c).addScaledVector(face, c.foot.r * 0.22).setY(c.t.y + c.foot.middle.y + BACK);

	/** Has what stands on the cut lean `at` far over `way`, turning on the wood that is left. */
	function leans({ crown, foot, high, t: tree, face }: Cutting, way: Vector3, at: number): void {
		const turn = over(hinged({ t: tree, foot }, face ?? way), way, at);
		felled.moves.get(named(tree))?.copy(turn);
		const now = turn.clone().multiply(stood(tree));
		for (const m of [crown, high.bark]) {
			m.setMatrixAt(0, now);
			m.instanceMatrix.needsUpdate = true;
		}
		high.wood.matrix.makeRotationY(tree.yaw).setPosition(tree.x, tree.y, tree.z).premultiply(turn);
		high.wood.matrixWorldNeedsUpdate = true;
	}

	function falling(dt: number): void {
		const { falls, crown, high, t: tree, a, work, foot } = job!;
		if (!falls) return;
		const mid = heart(job!);
		if (falls.at < falls.flat || falls.pace) {
			const was = topples(falls.at, falls.pace, falls.flat, dt);
			const hits = was.landed && falls.pace > 0.1;
			falls.at = was.at;
			falls.pace = was.landed && Math.abs(was.pace) < 0.08 ? 0 : was.pace;
			leans(job!, falls.way, falls.at);
			if (hits) thuds(mid);
			return;
		}
		// It lies until it is cut up.
		const [way, face] = [falls.way, job!.face ?? falls.way];
		const lies = { way: Math.atan2(way.x, way.z), face: Math.atan2(face.x, face.z), flat: falls.flat, many: logs(a, foot.r, work.flaws), cut: 0, flaws: work.flaws };
		const apart = forest.apart(tree.kind)!;
		scene.remove(crown);
		if (job!.own) crown.geometry.dispose();
		felled.moves.delete(named(tree));
		stumps.set(named(tree), { t: tree, middle: mid, r: foot.r, all: [job!.roots, job!.low.bark, job!.low.wood] });
		laid(tree, a, lies, foot, job!.cut, apart.crown, { all: [high.bark, high.wood], drop: () => drop([high]) });
		if (work.spotless) pack.news.push(words('news.fell_spotless'));
		pack.news.push(words('news.fell_lies'));
		job = null;
		lying = chop.out && !chop.leaving ? (down()?.l ?? buck.at(named(tree))) : null;
	}

	/** Has a tree lie as it fell. */
	function laid(tree: Tree, a: Action, lies: Lain, foot: Foot, cut: number, crown: BufferGeometry, butt: Parameters<typeof buck.lay>[0]['butt']): void {
		const toward = (a: number) => new Vector3(Math.sin(a), 0, Math.cos(a));
		buck.lay({ t: tree, a, lain: lies, by: over(hinged({ t: tree, foot }, toward(lies.face)), toward(lies.way), lies.flat).multiply(stood(tree)), base: cleared(crown, tree.size), butt, cut: cut + BACK });
	}

	/** It comes down. */
	function thuds(mid: Vector3): void {
		const { way } = job!.falls!;
		const at = new Vector3();
		const ink = (['cloth', 'crust', 'rust'] satisfies Ink[]);
		for (let k = 2; k < 9; k += 1.4) {
			at.copy(mid).addScaledVector(way, k);
			chips.floor = at.y = ground(at);
			at.y += 0.5;
			chips.burst(at, UP, 9, inkAt(ink[Math.floor(k) % 3]), 1.1);
		}
		const off = Math.hypot(feet.x - mid.x, feet.z - mid.z);
		const jolts = Math.max(0, 1 - off / 14) * 0.05;
		me.pitch -= jolts;
		jarred += jolts;
		const [x, z] = [feet.x - mid.x, feet.z - mid.z];
		const [ahead, aside] = [x * way.x + z * way.z, Math.abs(x * way.z - z * way.x)];
		if (ahead > 0.3 && ahead < 8 * job!.t.size && aside < job!.foot.r + 0.35 && game.life.hurt(pack.soften(CRUSHES))) {
			game.jolt.set(0.16, 0, 0.1);
			pack.news.push(words('news.fell_under'));
		}
	}

	/** Draws the stumps near the player that a save or a walk brought in sight, one at a time. */
	function restump(): void {
		for (const name of gone.keys()) {
			const tree = byName.get(name);
			if (!tree || bush(tree) || job?.t === tree) continue;
			STUMPS.add(`${tree.x},${tree.z}`);
			const has = stumps.get(name);
			const off = Math.hypot(tree.x - feet.x, tree.z - feet.z);
			if (has && off > DRAWN + 20) unstump(name);
			if (has || off > DRAWN) continue;
			const [at, apart] = [footed(tree), forest.apart(tree.kind)];
			if (!at || !apart) continue;
			const work = new Felling(2);
			[work.high, work.low, work.back] = [2, 2, 2];
			const { low, high } = pieces(tree, at.foot, at.cut, new Vector3(Math.cos(tree.own * 6.28), 0, Math.sin(tree.own * 6.28)), work);
			high.bark.geometry.dispose();
			high.wood.geometry.dispose();
			const all = [alone(apart.roots, forest.stands[0], tree), low.bark, low.wood];
			scene.add(...all);
			stumps.set(name, { t: tree, middle: heart({ t: tree, foot: at.foot }), r: at.foot.r, all });
			const lies = waits.get(name);
			if (lies) laid(tree, felling(tree), lies, at.foot, at.cut, apart.crown, null);
			waits.delete(name);
			return;
		}
	}
	function unstump(name: string): void {
		const s = stumps.get(name);
		if (!s) return;
		scene.remove(...s.all);
		// The roots' shape is the forest's own.
		for (const o of s.all.slice(1)) (o as Mesh).geometry.dispose();
		stumps.delete(name);
	}

	function sorted(): void {
		const now = woods();
		if (now !== all) {
			all = now;
			byName.clear();
			for (const tree of now) byName.set(named(tree), tree);
			for (const name of gone.keys()) {
				const tree = byName.get(name);
				if (tree && !bush(tree) && job?.t !== tree) forest.leave(name);
			}
			looked.setX(Infinity);
		}
		if (Math.hypot(looked.x - feet.x, looked.z - feet.z) < 2) return;
		looked.set(feet.x, 0, feet.z);
		near = now.filter((tree) => Math.abs(tree.x - feet.x) < 5 && Math.abs(tree.z - feet.z) < 5);
	}

	function grows(dt: number): void {
		for (const [name, left] of gone) {
			const [base, bough] = name.split('#');
			// The boughs of a felled tree grow with it.
			if (bough && gone.has(base)) continue;
			const tree = byName.get(base);
			const by = tree && Math.hypot(tree.x - feet.x, tree.z - feet.z) < (bush(tree) ? 20 : UNSEEN);
			const now = Math.max(by || job?.t === tree ? 1e-3 : 0, left - dt);
			if (now) gone.set(name, now);
			else {
				gone.delete(name);
				if (bough) {
					if (tree) lop.grown(tree);
					continue;
				}
				unstump(name);
				buck.leave(name);
				waits.delete(name);
				if (tree) lop.clear(tree);
				if (tree) STUMPS.delete(`${tree.x},${tree.z}`);
				forest.stand(name);
			}
		}
	}

	/** Lets go of the twig in the hand, bent as far as it is. */
	function lets(): void {
		if (!bough || bough.bent === null) return;
		const a = action('woodcutting', 'gather-branches');
		const level = skills.level('woodcutting');
		const how = picked(bough.bent, snaps(ease(a, level)));
		bough.bent = null;
		bough.left--;
		twig.visible = false;
		const at = right.hand.getWorldPosition(new Vector3()).applyMatrix4(camera.matrixWorld);
		chips.floor = ground(feet);
		if (how !== 'snaps') chips.burst(at, look, 8, inkAt('cloth'), 0.6);
		const [from, leaves] = [wooded(bough.t), action('woodcutting', 'gather-leaves')];
		if (how === 'snaps') takes(from, () => pays(game, 'woodcutting', a, true), a.ref);
		if (how !== 'tears') takes(from, () => pays(game, 'woodcutting', leaves, true), leaves.ref);
		pack.news.push(words(how === 'snaps' ? 'news.twig_snaps' : how === 'springs' ? 'news.twig_springs' : 'news.twig_tears'));
		if (bough.left) return;
		gone.set(named(bough.t), GROWS);
		pluck.put();
	}

	function packing(answers: number | null, asks: boolean): void {
		const a = action('woodcutting', 'compress-log');
		if (asks || !calm(game) || !packs || Math.hypot(packs.x - feet.x, packs.z - feet.z) > LEAVES) return void (packs = t.talk = null);
		if (answers === 1 && skills.level('woodcutting') >= a.required_level) {
			if (spends(pack, a)) pays(game, 'woodcutting', a, false);
			else pack.news.push(words('news.few_logs'));
			packs = t.talk = null;
		}
	}

	return (dt) => {
		const { answers, asks, holds, strikes } = asked(t);
		sorted();
		grows(dt);
		restump();
		lop.update(dt, byName);
		buck.update(dt);
		chips.update(dt, camera.position);
		bits.update(dt, camera.position);
		if (jarred) {
			const back = jarred < 1e-4 ? jarred : jarred * (1 - Math.exp(-dt * STEADIES));
			jarred -= back;
			me.pitch += back;
		}
		camera.getWorldDirection(look);
		const up = game.life.dead === null && !game.rides;
		if (packs) packing(answers, asks);
		const on = !packs && !chop.out && !pluck.out && free(game) && !job?.falls ? aimed() : null;
		const lies = !on && !packs && !chop.out && !pluck.out && free(game) && !job?.falls ? down() : null;
		t.at = on !== null || lies !== null;
		if (lies && asks) {
			if (!pack.tool(FELLS)) pack.news.push(words('news.no_axe'));
			else {
				heals();
				lying = lies.l;
				swings = false;
				chop.take();
			}
		}
		if (on && asks) {
			if (on.stump) {
				packs = new Vector3(on.t.x, 0, on.t.z);
				t.talk = choices(game, 'woodcutting', [action('woodcutting', 'compress-log')], words('talk.woodcutting.name'), words('talk.woodcutting.line'));
			} else if (bush(on.t)) {
				bough = { t: on.t, left: TWIGS, bent: null };
				pluck.take();
			} else begin(on.t);
		}
		if (job) {
			const off = Math.hypot(job.t.x - feet.x, job.t.z - feet.z);
			if (chop.out && !chop.leaving && !job.falls && ((asks && !on) || !up || off > LEAVES)) chop.put();
			if (chop.out && strikes) strike();
			if (job.falls) falling(dt);
			else {
				job.work.rock(dt);
				if (job.face && job.work.back) leans(job, job.face, ROCKS * (1 + job.work.rocks) * (job.work.back / job.work.wants));
				if (!chop.out && (!job.face || off > UNSEEN)) heals();
			}
		}
		if (lying && !job) {
			if (chop.out && !chop.leaving && ((asks && !lies) || !up || buck.far(lying) > LEAVES)) chop.put();
			if (chop.out && strikes) strike();
			if (!chop.out || !buck.has(lying.name)) lying = null;
		}
		if (bough) {
			if (!pluck.leaving && ((asks && !on) || !up || Math.hypot(bough.t.x - feet.x, bough.t.z - feet.z) > LEAVES)) {
				twig.visible = false;
				bough.bent = null;
				pluck.put();
			} else if (pluck.ready || bough.bent !== null) {
				if (bough.bent === null && strikes && bough.left) {
					bough.bent = 0;
					twig.visible = true;
				} else if (bough.bent !== null) {
					bough.bent = bends(bough.bent, dt);
					if (!holds || bough.bent >= 1) lets();
				}
			}
		}
		chop.update(dt);
		pluck.update(dt);
		if (!pluck.out) bough = null;
		for (const bow of bows) bow.by(bough?.bent ?? 0);
		const s = chop.ready ? spot() : null;
		const b = chop.ready ? limbed(s) : null;
		const cuts = lying && !job && chop.ready ? down() : null;
		const log = lying && !job && chop.ready && !cuts?.bough ? buck.mark(cuts?.l ?? lying, SEEN) : null;
		mark.visible = !!(s || b || cuts?.bough || log);
		if (cuts?.bough || log) {
			const { at, r, good } = cuts?.bough ? { at: cuts.bough.at, r: girth(cuts.bough.b, cuts.l.t.size), good: cuts.bough.good } : { ...log!, good: !!cuts?.trunk?.good };
			mark.position.copy(at).addScaledVector(camera.position.clone().sub(at).normalize(), r + 0.012);
			mark.lookAt(camera.position);
			mark.scale.setScalar(good ? 1.5 : 0.6);
		} else if (b) {
			const to = camera.position.clone().sub(b.at).normalize();
			mark.position.copy(b.at).addScaledVector(to, girth(b.b, job!.t.size) + 0.012);
			mark.lookAt(camera.position);
			mark.scale.setScalar(b.good ? 1.5 : 0.6);
		} else if (s && job) {
			const mid = heart(job);
			mark.position.copy(s.there).add(new Vector3(s.there.x - mid.x, 0, s.there.z - mid.z).normalize().multiplyScalar(0.012));
			mark.rotation.set(0, 0, 0);
			mark.rotation.y = Math.atan2(s.there.x - mid.x, s.there.z - mid.z);
			mark.scale.setScalar(hits(s) ? 1.5 : 0.6);
		}
		t.out = chop.out || pluck.out;
		t.gauge = gauge();
		t.says = lying && !job && chop.out ? (chop.leaving ? [] : [[words('keys.click'), words(cuts?.bough ? 'prompts.chop_bough' : 'prompts.cut_log')], ['E', words('prompts.stow_axe')]]) : lies ? [['E', pack.tool(FELLS) ? words('prompts.cut_fallen') : words('prompts.fell_no_axe', { what: words('prompts.cut_fallen') })]] : says(on, s, b);
	};

	/** Whether a stroke there would go where one is wanted. */
	function hits({ h, side }: NonNullable<ReturnType<typeof spot>>): boolean {
		const { work } = job!;
		if (work.notched) return side === 'back' && Math.abs(h - BACK) < work.near;
		const above = h > 0;
		return side === 'face' && Math.abs(Math.abs(h) - work.lip(above)) < work.near && (above ? work.high <= work.low : work.low <= work.high);
	}

	function bent(much: number): Aim {
		const aim = blend(right.aim(OUT), right.aim(BENT), much);
		// It shakes as it is about to give.
		if (much > 0.55) aim.at.x += Math.sin(much * 90) * 0.004;
		return aim;
	}

	function gauge() {
		if (bough && pluck.out && !pluck.leaving) return { heat: bough.bent ?? 0, band: snaps(ease(action('woodcutting', 'gather-branches'), skills.level('woodcutting'))), done: 1 - bough.left / TWIGS, flaws: 0 };
		if (!job || !chop.out || chop.leaving || job.falls || !job.work.back) return null;
		const { back, flaws, opens, rocks, wants } = job.work;
		return { heat: (rocks + 1) / 2, band: { low: (opens + 1) / 2, high: 1 }, done: back / wants, flaws };
	}

	/** What E and the mouse would do. */
	function says(on: ReturnType<typeof aimed>, s: ReturnType<typeof spot>, b: Aimed | null): [string, string][] {
		const level = skills.level('woodcutting');
		const much = along(skills, 'woodcutting', level);
		if (pluck.out) return pluck.leaving ? [] : [[words('keys.hold', { key: words('keys.click') }), words('prompts.bend_twig')], ['E', words('prompts.fell_leave')]];
		if (chop.out && job) {
			if (chop.leaving) return [];
			if (b) return [[words('keys.click'), words('prompts.chop_bough')], ['E', words('prompts.stow_axe')]];
			const { work } = job;
			const what = work.notched ? (s?.side === 'back' ? (work.back ? 'prompts.fell_rock' : 'prompts.fell_back') : 'prompts.fell_behind') : s && s.side !== 'face' ? 'prompts.fell_face' : work.high <= work.low ? 'prompts.fell_high' : 'prompts.fell_low_cut';
			return [[words('keys.click'), work.notched ? words(what) : `${words(what)} · ${words('prompts.fell_skill', { level, much })}`], ['E', words('prompts.stow_axe')]];
		}
		if (!on) return [];
		if (on.stump) return [['E', words('prompts.pack_logs')]];
		if (bush(on.t)) return [['E', words('prompts.pick_bush')]];
		const a = felling(on.t);
		if (level < a.required_level) return [['E', words('prompts.fell_needs', { what: gloss(a.name), level: a.required_level })]];
		return [['E', pack.tool(FELLS) ? gloss(a.name) : words('prompts.fell_no_axe', { what: gloss(a.name) })]];
	}
}
