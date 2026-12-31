import { Group, Matrix4, Mesh, Quaternion, Vector3 } from 'three';
import { facing, type Pose, type Triple } from '../arms';
import { HELD, type Brand } from '../brands';
import type { Torch } from '../dungeon';
import type { Game, System } from '../game';
import { WARDS } from '../guard';
import { DRAWS, HIP, SHEATHES, wielding, type Aim } from '../moves';
import { LIGHT, TORCH, nameFor } from '../pack';
import { surface } from '../psx';
import { unseen } from '../shadow';
import { CLEAN, grip, made, shield, socket, type ShieldRef } from '../shield';
import type { Flame } from '../props';
import { LANDS } from './guard';
import { DRAWN, FLUNG, STOOP, THIN, bare, fling, hanging, lifts, lying, shine } from './torch';
import { lays } from '../tally';
import { words } from '../words';

/** How the arm bears it: low and to the side, raised before a blow, and turned to have a torch put in. */
const REST: Pose = { at: [0.13, -0.24, -0.45], point: [-0.9, 0.17, -0.4], palm: [-0.38, 0.14, 0.91], curl: 1 };
const RAISED: Pose = { at: [0.08, -0.16, -0.38], point: [-0.86, 0.12, -0.5], palm: [-0.48, 0.08, 0.87], curl: 1 };
/** Thrust out at someone, and knocked out to the side. */
const SHOVED: Pose = { at: [0.02, -0.12, -0.56], point: [-0.86, 0.12, -0.5], palm: [-0.48, 0.08, 0.87], curl: 1 };
const ASIDE: Pose = { at: [0.3, -0.3, -0.36], point: [-0.62, 0.05, -0.78], palm: [-0.76, 0.2, 0.62], curl: 1 };
const SHOWS: Pose = { at: [0.11, -0.2, -0.4], point: [-0.82, 0.16, -0.55], palm: [-0.54, 0.12, 0.83], curl: 1 };
/** Where a torch comes out of the belt. */
const BELT: Pose = { at: [0.24, -0.5, -0.16], point: [-0.1, -0.5, -0.8], palm: [-0.95, 0, 0.1], curl: 0.95 };
/** How long each part of the right hand's work takes, in seconds. */
const TAKES = { sheathe: SHEATHES, reach: 0.26, bring: 0.3, back: 0.2, draw: DRAWS, wind: 0.14, throw: 0.1 };
/** How fast the shield comes up, a second, how fast it is knocked aside and comes back, and how far it comes, in metres. */
const COMES = 5;
const THROWN = 12;
const BACK = 4;
const RISE = 0.55;
/** How light its wood and iron are next to the page's. */
const BRIGHT = 0.9;
/** How far a blow drives it back, in metres. */
const GIVES = 0.05;
/** How far above the left fist the right takes hold of a torch there, in metres. */
const OVER = 0.09;

type Source = 'left' | 'belt' | 'set' | { take: Flame } | { lift: Brand };
type Goal = 'belt' | 'set' | 'throw' | { put: Torch };
/** One stretch of the right hand's way: where it ends, and what it does there. */
interface Step {
	long: number;
	/** Left out, it comes back to rest. */
	to?: () => Aim;
	does?: () => void;
}

/** The shield on the left arm, and the right hand that puts the torch in it and takes it out, its sword sheathed meanwhile. */
export function shields(game: Game): System {
	const { bearing, feet, hands, legs, life, pack, stage, torch, walls, warren } = game;
	const { camera, near, world } = stage;
	const { left, right } = hands;
	const state = game.shield;
	const { held } = torch;
	const look = () => surface({ map: walls, place: camera.matrixWorld, wrought: CLEAN });
	const [bareLook, painted] = [look(), look()];
	bareLook.uniforms.uTint.value.setScalar(BRIGHT);
	const body = new Group();
	body.visible = false;
	near.add(body);
	const shapes = new Map<ShieldRef, Mesh>();
	const shade = unseen(new Mesh(undefined, bareLook));
	shade.frustumCulled = shade.matrixAutoUpdate = shade.visible = false;
	world.add(shade);
	const arms = [bearing.left, left.hand];
	let on: ShieldRef | null = null;
	let [out, raised] = [0, 0];
	/** How far it is turned for the torch, 0 to 1. */
	let shows = 0;
	/** How far it is knocked aside, 0 to 1. */
	let aside = 0;
	/** Where the torch is. Out of sight is at the belt. */
	let where: 'right' | 'set' | 'belt' = pack.torch ? 'set' : 'belt';
	let work: { steps: Step[]; n: number; t: number; from: Aim | null; low: boolean } | null = null;
	const own = new Quaternion();
	/** Where the right hand is with its work. The bow has it at its own. */
	let aims: Aim | null = null;
	const mine = { aim: () => aims!, out: 0 };
	const free = () => {
		work = null;
		state.busy = false;
		if (hands.works === mine) hands.works = null;
	};

	function dress(ref: ShieldRef): void {
		on = ref;
		let mesh = shapes.get(ref);
		if (!mesh) {
			const { paint } = made(ref);
			mesh = new Mesh(shield(ref), !paint ? bareLook : [bareLook, painted]);
			shapes.set(ref, mesh);
		}
		painted.uniforms.uTint.value.setRGB(...(made(ref).paint ?? [1, 1, 1])).multiplyScalar(BRIGHT);
		body.clear();
		body.add(mesh);
		shade.geometry = mesh.geometry;
	}

	const mixed = (a: Pose, b: Pose, t: number): Pose => {
		const mix = (p: Triple, q: Triple) => p.map((v, i) => v + (q[i] - v) * t) as Triple;
		return { at: mix(a.at, b.at), point: mix(a.point, b.point), palm: mix(a.palm, b.palm), curl: a.curl };
	};

	/** The right fist round a torch that stands along `stem`, `at` the place where it is held. */
	function fist(at: Vector3, stem: Vector3, ahead: Vector3, curl = 0.95): Aim {
		const { turn } = right.aim(wielding([0, 0, 0], stem.toArray(), ahead.toArray()));
		const wrist = right.wristFor(at, turn).sub(right.shoulder).clampLength(0, right.reach * 0.96).add(right.shoulder);
		return { at: wrist, turn, curl };
	}
	const upright = () => new Vector3(0, 1, 0).applyQuaternion(camera.quaternion.clone().invert());
	/** In the shield, as that now is. */
	function seated(): Aim {
		const stem = new Vector3(0, 1, 0).applyQuaternion(body.quaternion);
		const at = socket(on!).applyMatrix4(body.matrix).addScaledVector(stem, -HELD * THIN);
		return fist(at, stem, new Vector3(-0.75, 0, -0.65));
	}
	const onWall = ({ x, y, z }: Torch): Aim => fist(camera.worldToLocal(new Vector3(x, y - HELD, z)), upright(), new Vector3(-0.1, 0, -1));

	function from(source: Source): Aim {
		if (source === 'belt') return right.aim(BELT);
		if (source === 'set') return seated();
		if (source === 'left') {
			const stem = new Vector3(0, 1, 0).applyQuaternion(held.quaternion);
			return fist(held.position.clone().addScaledVector(stem, OVER - HELD * THIN), stem, new Vector3(-0.6, 0, -0.8));
		}
		if ('take' in source) return onWall(source.take);
		if (!source.lift.body) return right.aim(BELT);
		const [head, foot] = source.lift.body.points;
		const at = camera.worldToLocal(head.at.clone().lerp(foot.at, 0.6));
		return fist(at, upright(), new Vector3(-0.1, -0.4, -1));
	}

	/** Takes the torch. Returns whether there was one to take, and room. */
	function grab(source: Source): boolean {
		if (typeof source === 'string') {
			state.waits = false;
			where = 'right';
			return true;
		}
		if ('take' in source ? !warren.burns(source.take) : !source.lift.body || !game.brands.all.includes(source.lift)) return false;
		const had = pack.torch;
		if ('lift' in source) {
			if (!lifts(game, source.lift)) return false;
		} else if (!pack.light()) {
			pack.news.push(words('news.no_room_torch'));
			return false;
		} else warren.pull(source.take);
		torch.snaps = 'take' in source;
		torch.lit = 1;
		// The second goes away at once, and is a shadow in the hand only as long as that takes.
		if (!had) where = 'right';
		return true;
	}

	function put(goal: Goal): void {
		if (goal === 'set') where = 'set';
		else if (goal === 'belt') {
			if (pack.bare(LIGHT)) where = 'belt';
			else {
				pack.news.push(words('news.no_room', { item: nameFor(TORCH) }));
				where = 'set';
			}
		} else {
			if (goal === 'throw') fling(game, held, () => pack.spend());
			else {
				warren.hang(goal.put);
				torch.snaps = true;
				lays(() => pack.spend());
			}
			torch.lit = 0;
			where = 'belt';
		}
	}

	/** Sets the right hand to work: it sheathes the sword, if there is one, takes a torch from one place to another, and draws again. */
	function begin(source: Source, goal: Goal): void {
		const armed = pack.sword !== null;
		const low = typeof source !== 'string' && 'lift' in source;
		const second = typeof source !== 'string' && pack.torch;
		const steps: Step[] = [];
		if (armed) steps.push({ long: TAKES.sheathe, to: () => right.aim(hands.hip), does: () => void (state.sheathed = true) });
		steps.push({
			long: TAKES.reach,
			to: () => from(source),
			does: () => {
				// With nothing in it, the hand only goes back.
				if (!grab(source)) work!.steps.splice(work!.n + 1, work!.steps.length - work!.n - 1 - (armed ? 2 : 1));
			},
		});
		if (goal === 'throw') steps.push({ long: TAKES.wind, to: () => right.aim(DRAWN) }, { long: TAKES.throw, to: () => right.aim(FLUNG), does: () => put('throw') });
		else if (second) steps.push({ long: TAKES.back, to: () => right.aim(BELT) });
		else steps.push({ long: TAKES.bring, to: () => (goal === 'set' ? seated() : goal === 'belt' ? right.aim(BELT) : onWall(goal.put)), does: () => put(goal) });
		if (armed) steps.push({ long: TAKES.back, to: () => right.aim(hands.hip), does: () => void (state.sheathed = false) });
		steps.push({ long: TAKES.draw });
		work = { steps, n: 0, t: 0, from: null, low };
		state.busy = true;
	}

	/** Ends it wherever it has got to. */
	function drop(): void {
		if (work?.low) {
			game.sink = 0;
			legs.stoops = false;
		}
		free();
		state.sheathed = state.waits = false;
		where = pack.torch && pack.shield ? 'set' : 'belt';
	}

	const ease = (t: number) => t * t * (3 - 2 * t);
	function go(dt: number): void {
		const w = work!;
		w.t += dt;
		while (w.t >= w.steps[w.n].long) {
			const step = w.steps[w.n];
			w.t -= step.long;
			w.from = step.to?.() ?? null;
			step.does?.();
			if (++w.n >= w.steps.length) return free();
		}
		const { long, to } = w.steps[w.n];
		const t = ease(w.t / long);
		const next = to?.();
		const was = w.from;
		hands.works = mine;
		// Eased by the hand itself as it comes and goes.
		mine.out = !next ? 1 - w.t / long : was ? 1 : w.t / long;
		if (!next || !was) aims = next ?? was;
		else aims = { at: was.at.clone().lerp(next.at, t), turn: was.turn.clone().slerp(next.turn, t), curl: was.curl + (next.curl - was.curl) * t };
		if (w.low) {
			const reach = w.steps.findIndex((s) => s.long === TAKES.reach);
			const down = w.n < reach ? 0 : w.n === reach ? t : w.n === reach + 1 ? 1 - t : 0;
			game.sink = STOOP * down;
			legs.stoops = down > 0.3;
		}
	}

	/** What the player asks of the torch, and what the shield does of itself. */
	function heed(): void {
		const { asked, stows } = torch;
		torch.asked = torch.stows = false;
		if (work || hands.works || hands.move || hands.fetches || state.waits || out < 1) return;
		if (asked) {
			const lift = lying(game);
			const take = lift ? null : hanging(game);
			const spot = lift || take ? null : bare(game);
			const goal = pack.torch ? 'belt' : 'set';
			if (lift) return begin({ lift }, goal);
			if (take) return begin({ take }, goal);
			if (where === 'set' && pack.torch) return begin('set', spot ? { put: spot } : 'throw');
		}
		if (stows && pack.torch && where === 'set') begin('set', 'belt');
	}

	function place(): void {
		left.grip.updateWorldMatrix(true, false);
		left.grip.getWorldQuaternion(own);
		const [thumb, palm] = [new Vector3(0, 1, 0), new Vector3(1, 0, 0)].map((v) => v.applyQuaternion(own));
		body.quaternion.copy(facing(palm, thumb));
		const fist = left.grip.getWorldPosition(new Vector3()).addScaledVector(palm, 0.004);
		body.position.copy(fist).sub(grip(on!).applyQuaternion(body.quaternion)).addScaledVector(palm, state.struck * GIVES);
		body.position.y -= RISE * (1 - out) ** 2;
		body.updateMatrix();
		body.updateMatrixWorld();
		// On the body that throws the player's shadow it is on the same arm.
		const [there, here] = arms;
		there.updateWorldMatrix(true, false);
		shade.matrix.multiplyMatrices(there.matrixWorld, new Matrix4().copy(here.matrixWorld).invert().multiply(body.matrixWorld));
	}

	/** Puts the torch where it is now, and lights the room from there. */
	function carry(): void {
		held.visible = pack.torch && (where === 'right' || (where === 'set' && out > 0));
		if (where === 'set' && held.visible) {
			held.quaternion.copy(body.quaternion);
			held.position.copy(socket(on!)).applyMatrix4(body.matrix);
		} else if (held.visible) {
			right.grip.updateWorldMatrix(true, false);
			right.grip.getWorldQuaternion(own);
			const stem = new Vector3(0, 1, 0).applyQuaternion(own);
			held.quaternion.copy(facing(new Vector3(0, 0, -1).applyQuaternion(own), stem));
			held.position.copy(right.grip.getWorldPosition(new Vector3())).addScaledVector(stem, HELD * THIN);
		}
		shine(game, held.visible ? (where === 'set' ? out : 1) : 0);
	}

	return (dt) => {
		const ref = pack.shield;
		if (ref !== on) {
			if (ref && !on) {
				// Out of the left hand, if that has it: the arm takes the shield once it is free.
				state.waits = held.visible && pack.torch && !pack.bow && !hands.touch;
				where = 'belt';
			}
			if (ref) dress(ref);
			else {
				drop();
				on = null;
				out = raised = 0;
				body.visible = shade.visible = state.up = hands.shielded = false;
			}
		}
		if (!ref) return;
		const gone = life.dead !== null;
		const away = hands.touch !== null || hands.conjures || game.carries !== null || gone;
		if (work && (away || (!pack.torch && where !== 'belt') || (state.waits && !pack.torch))) drop();
		if (!pack.torch && !work) {
			where = 'belt';
			state.waits = false;
		}
		if (!away && !work && !hands.works && !hands.move && !hands.fetches) {
			if (state.waits) begin('left', 'set');
			else if (pack.torch && where === 'belt' && out === 1) begin('belt', 'set');
		}
		heed();
		if (work) go(dt);
		if (work || (away && !hands.armed)) game.blocking = false;

		const toward = (v: number, up: boolean, rate: number) => Math.min(1, Math.max(0, v + (up ? dt : -dt) * rate));
		out = toward(out, !away && !state.waits, COMES);
		raised = toward(raised, game.blocking && !hands.move, 1 / WARDS[ref].rises);
		aside = game.guard.broken > 0.25 ? toward(aside, true, THROWN) : toward(aside, false, BACK);
		const { shove } = state;
		const thrust = !shove ? 0 : shove.t < LANDS ? (shove.t / LANDS) ** 2 : 1 - ease((shove.t - LANDS) / (1 - LANDS));
		shows = toward(shows, work !== null, COMES);
		state.up = out === 1 && !work;
		state.struck *= Math.exp(-dt * 10);
		hands.shielded = true;
		torch.lit = toward(torch.lit, pack.torch && !gone, 4);
		torch.out = pack.torch && where === 'set' && state.up ? 1 : 0;
		body.visible = shade.visible = out > 0;
		if (state.waits) return;
		hands.holds = out > 0 ? { pose: mixed(mixed(mixed(mixed(REST, SHOWS, ease(shows)), RAISED, ease(raised)), SHOVED, thrust), ASIDE, ease(aside)), out } : null;
		if (body.visible) place();
		carry();
	};
}
