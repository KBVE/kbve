import { Group, Matrix4, Mesh, Quaternion, Vector3, type Object3D } from 'three';
import type { Arrow } from '../arrows';
import { seen, type Game, type System } from '../game';
import { BEARS, cold, scald, temper, type Heat } from '../hilt';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import type { Pose } from '../arms';
import { LONG, SNAPS, arrow, bow, snapped } from '../bow';
import type { Aim } from '../moves';
import { ARROW, BROKEN, SWORD, nameFor } from '../pack';
import { surface } from '../psx';
import type { HeldItem } from '../rows';
import { casts } from '../shadow';
import { Rod } from '../staff';
import { poled } from '../staves';
import { swordPage } from '../sword';
import { Loose } from '../verlet';
import { rite, wake } from './necromancy';
import { hung, middleOf, unhang } from './portraits';
import { search, spoils } from './spoils';
import { lays, lifted, tally } from '../tally';
import { words } from '../words';

/** How far from the eye one on the floor can be to be taken, in metres, and how near the middle of the view, as a cosine. */
const REACH = 2.5;
const SEEN = 0.94;
/** Where a sword's two ends are along it, and how thick each is, in metres. */
const TIP = { y: 0.66, r: 0.012 };
const POMMEL = { y: -0.09, r: 0.022 };
/** How it leaves a burnt hand, ahead and up, in metres a second, and how far back the view starts, in radians. */
const JERKS = [1.4, 1.5];
const JOLT = 0.06;
/** How long the hand takes down to one on the floor and back up, in seconds, and how far the player stoops, in metres. */
const DOWN = 0.24;
const UP = 0.3;
const STOOP = 0.62;
/** The same for arrows, how long one is tugged at, and how much of their walk the player has meanwhile. */
const SLOW = 0.42;
const TUGS = 0.14;
const PACE = 0.3;
/** How far from the first others are taken with it, in metres, and how high over the feet one is taken without stooping. */
const BUNCH = 0.4;
const WAIST = 1;
/** The hand as it closes on one, how near it that leaves the eyes, and how far the player leans and how low they get for it at most, in metres. */
const PLUCKS: Pose = { at: [0.05, -0.13, -0.58], point: [-0.15, -0.35, -0.92], palm: [-0.45, -0.85, 0.25], curl: 0.35 };
const NEAR = 0.42;
const LEANS = 0.75;
const LOW = 0.95;

export type Look = ReturnType<typeof surface>;

/** A sword on the floor, or on its way there. */
export interface Dropped {
	item: HeldItem;
	mesh: Mesh<Mesh['geometry'], Look>;
	body: Loose;
	heat: Heat;
	/** What it is called to the tally. */
	pile?: string;
}

/** The sword on the floor that the player looks at. */
export function shed(game: Game): Dropped | null {
	const { camera } = game.stage;
	if (game.carries || game.hands.move) return null;
	const look = camera.getWorldDirection(new Vector3());
	let [best, most]: [Dropped | null, number] = [null, SEEN];
	for (const d of game.dropped) {
		const [tip, pommel] = d.body.points;
		// Anywhere along it will do.
		for (const k of [0, 0.3, 0.6, 0.9]) {
			const at = pommel.at.clone().lerp(tip.at, k);
			const to = at.clone().sub(camera.position);
			const on = to.dot(look) / to.length();
			if (to.length() < REACH && on > most && seen(game, at.setY(at.y + 0.08))) [best, most] = [d, on];
		}
	}
	return best;
}
/** The arrow the player looks at, and those like it that are close enough to be taken with it. */
export function spent(game: Game): Arrow[] {
	const { arrows } = game;
	const { camera } = game.stage;
	if (game.carries || game.hands.move || game.aims.archer.phase !== 'rest') return [];
	const look = camera.getWorldDirection(new Vector3());
	const all = arrows.list.filter((a) => arrows.frees(a) && (!a.of || game.lying.open(a.of)));
	let [best, most]: [Arrow | null, number] = [null, SEEN];
	for (const a of all) {
		const to = arrows.middle(a).sub(camera.position);
		const on = to.dot(look) / to.length();
		// In what it sticks in, its middle may be out of sight.
		if (to.length() < REACH && on > most && seen(game, arrows.middle(a).lerp(camera.position, 0.12))) [best, most] = [a, on];
	}
	if (!best) return [];
	const at = arrows.middle(best);
	return [best, ...all.filter((a) => a !== best && a.broken === best.broken && arrows.middle(a).distanceTo(at) < BUNCH)];
}

export const bearable = ({ heat }: Dropped) => heat.hilt < BEARS;

/** Has a sword look as hot as it is. */
export const glow = ({ uniforms }: Look, { blade, hilt }: Heat) => {
	uniforms.uHeat.value = blade;
	uniforms.uHilt.value = hilt;
};

/** Burns the hand that heats its sword for too long, and has the sword fall, lie, and be taken up again. */
export function hilt(game: Game): System {
	const { bearing, blade, feet, hands, heat, legs, life, pack, rod, stage, steel } = game;
	const { camera, world } = stage;
	const page = swordPage();
	const made = () => casts(new Mesh(blade.geometry, surface({ map: page, smooth: true, shine: 1.4, blood: steel, heats: true })));
	// Drawn once at the start, or the first to fall would stop the game.
	const early = made();
	early.position.y = -9;
	early.frustumCulled = early.visible = false;
	world.add(early);
	const others = new Rod('ash-staff', game.arrows.mesh.material as Look);
	others.group.position.y = -9;
	others.group.visible = false;
	world.add(others.group);
	game.later.push(early, rod.group, others.group);
	let act: { t: number; done: boolean; to: Dropped } | null = null;
	/** The hand on its way to something: what it does there, which returns what it comes back with; how far down that is, 0 to 1, and how well the player was as it set out. */
	let plucks: { t: number; done: boolean; takes: () => { arrows: number; broken?: boolean; bow?: boolean }; low: number; health: number; left: boolean; at: Vector3; far: number } | null = null;
	/** The hand at what it plucks; its fingers are past its wrist. */
	const mine = {
		out: 0,
		aim: (): Aim => {
			const { at, done, left } = plucks!;
			const arm = left ? hands.left : hands.right;
			const aim = arm.aim(PLUCKS);
			const to = arm.wristFor(camera.worldToLocal(at.clone()), aim.turn).sub(arm.shoulder).clampLength(0, arm.reach * 0.97).add(arm.shoulder);
			return { at: to, turn: aim.turn, curl: done ? 0.95 : PLUCKS.curl };
		},
	};
	const inked = surface({ map: (game.arrows.mesh.material as Look).uniforms.map.value, smooth: true, shine: 0.25, place: camera.matrixWorld });
	/** What it comes back with, whole or broken. */
	const bunches = [false, true].map((broken) => {
		const shape = mergeGeometries(arrow())!;
		if (broken) snapped(shape);
		shape.translate(0, -(LONG + (broken ? SNAPS : 0)) / 2, 0);
		const bunch = new Group();
		for (let i = 0; i < 3; i++) {
			const one = new Mesh(shape, inked);
			one.frustumCulled = false;
			one.rotation.set(i * 0.05, i * 2, i * -0.06);
			bunch.add(one);
		}
		bunch.visible = false;
		return bunch;
	});
	const stave = new Mesh(bow(), inked);
	stave.frustumCulled = stave.visible = false;

	/** Lies flat along its two ends. */
	function lay(mesh: Object3D, { points: [tip, pommel] }: Loose, much: number): void {
		const y = tip.at.clone().sub(pommel.at).normalize();
		const x = new Vector3(0, 1, 0).addScaledVector(y, -y.y);
		if (x.lengthSq() < 1e-3) x.set(1, 0, 0).addScaledVector(y, -y.x);
		x.normalize();
		mesh.quaternion.slerp(new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, y, x.clone().cross(y))), much);
		mesh.position.copy(pommel.at).addScaledVector(y, -POMMEL.y);
	}

	function drop(): void {
		const pile = tally.counts ? tally.calls() : undefined;
		const item = lays(() => pack.disarm(), pile);
		if (!item) return;
		const mesh = made();
		mesh.material.uniforms.uTint.value.copy((blade.material as Look).uniforms.uTint.value);
		blade.updateWorldMatrix(true, false);
		new Matrix4().multiplyMatrices(camera.matrixWorld, blade.matrixWorld).decompose(mesh.position, mesh.quaternion, mesh.scale);
		const wall = game.ground.struck(camera.position, mesh.position);
		if (wall) mesh.position.copy(wall.at).addScaledVector(wall.normal, 0.1);
		stage.scene.add(mesh);
		const along = new Vector3(0, 1, 0).applyQuaternion(mesh.quaternion);
		const way = camera.getWorldDirection(new Vector3()).setY(0).normalize().multiplyScalar(JERKS[0]).setY(JERKS[1]);
		const points = [TIP, POMMEL].map(({ y, r }) => ({ at: mesh.position.clone().addScaledVector(along, y), r }));
		const body = new Loose(points, [{ a: 0, b: 1 }], [way.clone().multiplyScalar(0.4), way], game.ground);
		game.dropped.push({ item, mesh, body, heat: { ...heat }, pile });
		Object.assign(heat, cold());
		game.blocking = false;
		arm();
	}

	/** Has it back in the hand, or in the pack if there is another there. */
	function regain(one: Dropped): boolean {
		const free = pack.worn.by_slot[SWORD] === undefined;
		if (!lifted(one.pile, () => pack.rearm(one.item))) return false;
		if (free) Object.assign(heat, one.heat);
		one.mesh.removeFromParent();
		one.mesh.material.dispose();
		game.dropped.splice(game.dropped.indexOf(one), 1);
		arm();
		return true;
	}

	function arm(): void {
		const { staff } = pack;
		hands.pole = poled(staff);
		hands.armed = bearing.sword.visible = pack.sword !== null && !game.shield.sheathed;
		blade.visible = hands.armed && !staff;
		rod.group.visible = hands.armed && !!staff;
		if (staff && staff !== rod.ref) rod.become(staff);
		bearing.sword.geometry = staff ? rod.wood.geometry : blade.geometry;
		if (!hands.armed && !pack.shield) game.blocking = false;
	}

	function reach(dt: number): void {
		const { to } = act!;
		act!.t += dt;
		if (!act!.done && act!.t >= DOWN) {
			act!.done = true;
			if (game.dropped.includes(to) && !regain(to)) pack.news.push(words('news.no_room', { item: nameFor(to.item.item_ref) }));
		}
		const { done, t } = act!;
		const out = life.dead !== null ? 0 : Math.max(0, done ? 1 - (t - DOWN) / UP : t / DOWN);
		hands.fetches = out;
		game.sink = STOOP * out * out * (3 - 2 * out);
		legs.stoops = out > 0.3;
		if (!out) act = null;
	}

	/** Takes arrows from where they are, as many as there is room for. */
	function collect(all: Arrow[]): { arrows: number; broken: boolean } {
		const { broken } = all[0];
		const ref = broken ? BROKEN : ARROW;
		let had = 0;
		for (const a of all) {
			if (!game.arrows.list.includes(a) || !game.arrows.frees(a)) continue;
			const left = a.of ? game.lying.take(a.of, (count) => pack.add(ref, count)) : lifted(a.pile, () => pack.add(ref));
			if (left === null) continue;
			if (left) {
				pack.news.push(words('news.no_room', { item: nameFor(ref) }));
				break;
			}
			game.arrows.take(a);
			had++;
		}
		return { arrows: had, broken };
	}

	function pluck(dt: number): void {
		const p = plucks!;
		p.t += dt;
		// Whoever is hit on the way there comes back with nothing.
		if (!p.done && life.now < p.health) [p.done, p.t] = [true, SLOW + TUGS + SLOW * (1 - Math.min(1, p.t / SLOW))];
		if (!p.done && p.t >= SLOW + TUGS) {
			p.done = true;
			const { arrows: had, broken = false, bow: strung = false } = p.takes();
			const bunch = bunches[+broken];
			(p.left ? hands.left : hands.right).grip.add(bunch, stave);
			stave.visible = strung;
			bunch.visible = had > 0 && !strung;
			bunch.children.forEach((one, i) => (one.visible = i < had));
		}
		const out = life.dead !== null ? 0 : Math.max(0, p.t < SLOW ? p.t / SLOW : 1 - Math.max(0, p.t - SLOW - TUGS) / SLOW);
		mine.out = out;
		if (p.left) hands.touch = mine;
		else hands.works = mine;
		const much = out * out * (3 - 2 * out);
		game.sink = LOW * p.low * much;
		game.leans = Math.min(LEANS, Math.max(0, p.far - NEAR)) * much;
		legs.stoops = out * p.low > 0.3;
		game.blocking = false;
		game.pace = out ? PACE : 1;
		hands.gathers = out > 0;
		if (out) return;
		if (hands.touch === mine) hands.touch = null;
		if (hands.works === mine) hands.works = null;
		for (const b of [...bunches, stave]) b.visible = false;
		plucks = null;
	}

	return (dt) => {
		arm();
		if (rod.group.visible) rod.update(dt, hands.move?.name === 'cast' && hands.staffed ? game.spell : null, hands.staffed ? game.gathered : 0);
		const asked = game.regains;
		game.regains = false;
		if (asked && !act && !plucks && !hands.move && (!hands.touch || hands.touch === game.aims.reach) && !hands.works) {
			const to = shed(game);
			const all = to ? [] : spent(game);
			if (to && bearable(to)) act = { t: 0, done: false, to };
			const off = to || all.length ? null : spoils(game);
			const dead = to || all.length || off ? null : rite(game);
			const face = dead?.gives || to || all.length || off ? null : hung(game);
			if (all.length || off || dead?.gives || face) {
				const at = off?.at ?? (dead?.gives ? dead.bones.at : face ? middleOf(face) : game.arrows.middle(all[0]));
				const takes = () => {
					if (off) {
						search(game, off);
						return { arrows: 0 };
					}
					if (all.length) return collect(all);
					if (face) unhang(game, face);
					else wake(game, dead!.bones);
					return { arrows: 0 };
				};
				plucks = { t: 0, done: false, takes, at, far: Math.hypot(at.x - feet.x, at.z - feet.z), low: Math.min(1, Math.max(0, 1.2 - (at.y - feet.y) / WAIST)), health: life.now, left: hands.armed && !pack.torch && !pack.shield };
			}
		}
		if (act) reach(dt);
		if (plucks) pluck(dt);

		const over = game.heating && hands.armed;
		const felt = temper(heat, dt, over);
		if (felt === 'warns' && over) pack.news.push(words('news.hilt_hot'));
		if (felt === 'scalds') {
			life.hurt(scald(life.now, Math.random()));
			game.jolt.x = JOLT;
			pack.news.push(words('news.hilt_burns'));
			drop();
		}
		hands.shivers = heat.hilt;
		glow(blade.material as Look, heat);
		for (const d of game.dropped) {
			temper(d.heat, dt, false);
			glow(d.mesh.material, d.heat);
			d.body.update(dt);
			lay(d.mesh, d.body, 1 - Math.exp(-dt * 14));
		}
		// Nobody comes back from the dead without it.
		if (life.dead !== null) for (const d of [...game.dropped]) regain(d);
	};
}
