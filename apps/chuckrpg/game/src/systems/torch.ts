import { Group, Mesh, Quaternion, Vector3, type PerspectiveCamera, type Texture } from 'three';
import { facing, type Pose, type Triple } from '../arms';
import type { Torch } from '../dungeon';
import { fire, flame } from '../fire';
import { seen, type Game, type System } from '../game';
import type { Aim } from '../moves';
import { HELD, type Brand } from '../brands';
import { LIGHT, TORCH } from '../pack';
import { surface } from '../psx';
import { torch as stick } from '../joinery';
import type { Flame } from '../props';
import { lays, lifted } from '../tally';
import { words } from '../words';

/** How far from the eye a torch can be taken or put up, in metres, and how near the middle of the view one must be, as a cosine. */
const REACH = 2.3;
const SEEN = 0.94;
/** How it is carried: out to the side, where it hides little. */
const POSE: Pose = { at: [0.33, -0.25, -0.5], point: [-0.15, -0.1, -1], palm: [-1, 0.05, 0.12], curl: 0.95 };
/** How large it is in hand next to one on a wall, for it is close to the eye, and its flame next to the rest of it. */
export const THIN = 0.8;
/** How it is held under the raised sword, to heat it. */
const HEATS: Pose = { at: [0.16, -0.3, -0.46], point: [-0.3, 0, -1], palm: [-0.95, -0.1, 0.2], curl: 0.95 };
/** How it is thrown: drawn back, and let go; when that is, when the hand is back, and how fast it goes, in seconds and metres a second. */
export const DRAWN: Pose = { at: [0.26, 0.02, -0.24], point: [-0.2, 0.75, -0.6], palm: [-0.75, 0.2, -0.6], curl: 0.95 };
export const FLUNG: Pose = { at: [0.06, -0.06, -0.5], point: [-0.1, -0.1, -1], palm: [-0.6, -0.8, 0], curl: 0.1 };
const LETS_GO = 0.22;
const THROWN = 0.38;
const FAST = 9.5;
/** How one is let go of to free the hand: ahead and up, in metres a second. */
const SHED = [1.1, 0.4] as const;
/** How far the player stoops for one on the floor, in metres. */
export const STOOP = 0.62;
const SMALL = 0.5;
/** How long the hand takes to a wall and back, in seconds, how fast it comes up with a torch, a second, and how far up that is, in metres. */
const OUT = 0.17;
const BACK = 0.22;
const COMES = 7;
const RISE = 0.5;

/** The torch on a wall that the player looks at and can take. */
export function hanging(game: Game): Flame | null {
	if (game.outside) return null;
	const { camera } = game.stage;
	const look = camera.getWorldDirection(new Vector3());
	let [best, most]: [Flame | null, number] = [null, SEEN];
	for (const t of game.warren.torches(game.feet)) {
		if (t.altar || t.hangs || t.wax) continue;
		const at = new Vector3(t.x, t.y - 0.1, t.z);
		const to = at.clone().sub(camera.position);
		const on = to.dot(look) / to.length();
		if (to.length() < REACH && on > most && seen(game, at)) [best, most] = [t, on];
	}
	return best;
}

/** Where the torch in hand would go on the wall the player looks at. */
export function bare(game: Game): Torch | null {
	if (game.outside || !game.pack.torch || game.hands.move?.name === 'cast') return null;
	const { position } = game.stage.camera;
	return game.warren.bare(position, game.stage.camera.getWorldDirection(new Vector3()).multiplyScalar(REACH).add(position));
}

/** The torch on the floor that the player looks at and can take. */
export function lying(game: Game): Brand | null {
	const { camera } = game.stage;
	if (game.carries || game.hands.holding) return null;
	const look = camera.getWorldDirection(new Vector3());
	let [best, most]: [Brand | null, number] = [null, SEEN];
	for (const b of game.brands.lying()) {
		if (b.of && !game.lying.open(b.of)) continue;
		const at = b.body!.points[0].at.clone().lerp(b.body!.points[1].at, 0.4);
		const to = at.clone().sub(camera.position);
		const on = to.dot(look) / to.length();
		if (to.length() < REACH + 0.2 && on > most && seen(game, at.setY(at.y + 0.1))) [best, most] = [b, on];
	}
	return best;
}

/** A torch as the player sees it in their own hand, its flame at the origin. */
export function inHand(walls: Texture, camera: PerspectiveCamera): Group {
	const held = new Group();
	held.add(new Mesh(stick(), surface({ map: walls, place: camera.matrixWorld, wrought: true })));
	const burns = new Mesh(flame(), fire(camera));
	burns.position.y = -0.11;
	burns.scale.setScalar(SMALL);
	burns.frustumCulled = false;
	held.add(burns);
	held.scale.setScalar(THIN);
	held.visible = false;
	return held;
}

/** Lets one go into the room, from where `held` is before the eye, once `does` has it out of the pack. */
export function fling({ brands, ground, lying, stage: { camera } }: Game, held: Group, does: () => void, [ahead, up]: readonly [number, number] = [FAST, 1.3]): void {
	const way = camera.getWorldDirection(new Vector3()).multiplyScalar(ahead);
	way.y += up;
	const at = held.position.clone().applyMatrix4(camera.matrixWorld);
	const stem = new Vector3(0, 1, 0).applyQuaternion(held.quaternion).applyQuaternion(camera.quaternion);
	const wall = ground.struck(camera.position, at);
	if (wall) at.copy(wall.at).addScaledVector(wall.normal, 0.12);
	const [of] = lying.lets([{ ref: TORCH, count: 1 }], does);
	const brand = brands.toss(at, stem, way);
	if (of) brand.of = of;
	else brand.pile = lying.pile;
}

/** Takes one off the floor. Returns whether there was room for it. */
export function lifts({ brands, lying, pack }: Game, brand: Brand): boolean {
	const left = brand.of ? lying.take(brand.of, () => Number(!pack.light())) : lifted(brand.pile, () => Number(!pack.light()));
	if (left) pack.news.push(words('news.no_room_torch'));
	if (left !== 0) return false;
	brands.remove(brand);
	return true;
}

/** Lights the room from the player's torch, as far up as it is: the rest of the way it is at their belt. */
export function shine(game: Game, out: number): void {
	const { feet, stage, torch } = game;
	const { camera } = stage;
	if (!torch.lit) return;
	const to = new Vector3(feet.x, feet.y + 1.1, feet.z);
	if (out) to.lerp(torch.held.position.clone().setY(torch.held.position.y + 0.12).applyMatrix4(camera.matrixWorld), out);
	const wall = feet.level.struck(camera.position, to);
	if (wall) to.copy(wall.at).addScaledVector(wall.normal, 0.15);
	torch.at.copy(to);
	game.fires.push(torch);
}

/** Takes torches off walls and floors, carries one in the left hand, or in the right beside a bow, and puts it up again or throws it. */
export function brand(game: Game): System {
	const { hands, legs, pack, stage, torch, warren } = game;
	const { camera, near } = stage;
	let right = pack.bow;
	let arm = right ? hands.right : hands.left;
	const reaches = (to: typeof hands.touch) => void (hands[right ? 'works' : 'touch'] = to);
	const taken = () => (right ? hands.works : hands.touch) !== null;
	const { held } = torch;
	near.add(held);
	let act: { t: number; done: boolean; to: { take: Flame } | { put: Torch } | { lift: Brand } | 'throw' } | null = null;
	let out = 0;
	/** How far the torch is under the sword, 0 to 1. */
	let under = 0;
	const [grip, palm] = [new Vector3(), new Vector3()];
	const own = new Quaternion();

	/** The fist as far toward where a torch on a wall is held as the arm goes. */
	function toward({ x, y, z }: Torch): Aim {
		const { turn } = arm.aim(POSE);
		const at = camera.worldToLocal(new Vector3(x, y - HELD, z));
		const { shoulder } = arm;
		return { at: at.sub(shoulder).clampLength(0, arm.reach * 0.96).add(shoulder), turn, curl: act!.done === (act!.to !== 'throw' && 'put' in act!.to) ? 0.35 : 0.95 };
	}

	function finish(): void {
		const { to } = act!;
		act!.done = true;
		if (to === 'throw') {
			fling(game, held, () => pack.spend());
			torch.lit = out = 0;
			return;
		}
		torch.snaps = !('lift' in to);
		if ('lift' in to) {
			if (!to.lift.body || !game.brands.all.includes(to.lift)) return;
			if (!lifts(game, to.lift)) return;
			torch.lit = out = 1;
		} else if ('take' in to) {
			if (!warren.burns(to.take)) return;
			if (!pack.light()) return void pack.news.push(words('news.no_room_torch'));
			warren.pull(to.take);
			torch.lit = out = 1;
		} else {
			warren.hang(to.put);
			lays(() => pack.spend());
			torch.lit = out = 0;
		}
	}

	const between = (a: Aim, b: Aim, t: number): Aim => ({ at: a.at.clone().lerp(b.at, t), turn: a.turn.clone().slerp(b.turn, t), curl: a.curl + (b.curl - a.curl) * t });

	/** The hand `t` seconds into a throw. */
	function throwing(t: number): Aim {
		const wind = LETS_GO * 0.55;
		return t < wind ? between(arm.aim(POSE), arm.aim(DRAWN), t / wind) : between(arm.aim(DRAWN), arm.aim(FLUNG), Math.min(1, (t - wind) / (LETS_GO - wind)));
	}

	/** A throw, or a reach for one on a wall or the floor. */
	function go(dt: number, busy: boolean): void {
		const { to } = act!;
		act!.t += dt;
		const flung = to === 'throw';
		const [lands, ends] = flung ? [LETS_GO, THROWN - LETS_GO] : [OUT, BACK];
		const low = !flung && 'lift' in to ? to.lift : null;
		if (!act!.done && (busy || act!.t >= lands)) {
			if (busy) {
				if (low) game.sink = 0;
				act = null;
				return reaches(null);
			}
			finish();
		}
		const { done, t } = act!;
		const gone = done ? 1 - (t - lands) / ends : flung ? 1 : t / lands;
		if (low) {
			game.sink = STOOP * Math.max(0, Math.min(1, gone));
			legs.stoops = gone > 0.3;
		}
		if (done && gone <= 0) {
			act = null;
			return reaches(null);
		}
		const aim = () => {
			if (to === 'throw') return throwing(t);
			if ('lift' in to) return toward(spot);
			return toward('take' in to ? to.take : to.put);
		};
		if (low?.body) {
			const [head, foot] = low.body.points;
			spot.copy(head.at).lerp(foot.at, 0.6).y += HELD;
		}
		reaches({ aim, out: Math.max(0, Math.min(1, gone)) });
	}
	const spot = new Vector3();
	const mixed = (t: number): Pose => {
		const mix = (a: Triple, b: Triple) => a.map((v, i) => v + (b[i] - v) * t) as Triple;
		return { at: mix(POSE.at, HEATS.at), point: mix(POSE.point, HEATS.point), palm: mix(POSE.palm, HEATS.palm), curl: POSE.curl };
	};

	return (dt) => {
		game.fires = [];
		// With a shield on that arm the other hand sees to it.
		if (pack.shield && !game.shield.waits) {
			if (act) {
				act = null;
				reaches(null);
				game.sink = 0;
				legs.stoops = false;
			}
			out = under = 0;
			torch.drops = game.heating = false;
			hands.bears = null;
			return;
		}
		const { asked } = torch;
		torch.asked = torch.stows = false;
		// It changes hands with whatever is taken in them.
		if (right !== pack.bow && !act) {
			right = pack.bow;
			arm = right ? hands.right : hands.left;
			out = 0;
		}
		const busy = game.life.dead !== null || (!right && (hands.conjures || game.carries !== null));
		if (torch.drops && pack.torch && right && !act) {
			fling(game, held, () => delete pack.worn.by_slot[LIGHT], SHED);
			torch.lit = out = 0;
		}
		torch.drops = false;
		if (asked && !game.shield.waits && !act && !busy && !taken()) {
			const lift = lying(game);
			const take = lift ? null : hanging(game);
			const put = lift || take ? null : bare(game);
			if (lift) act = { t: 0, done: false, to: { lift } };
			else if (take) act = { t: 0, done: false, to: { take } };
			else if (put) act = { t: 0, done: false, to: { put } };
			else if (pack.torch && out === 1) act = { t: 0, done: false, to: 'throw' };
		}
		if (act) go(dt, busy);

		// A spare one comes up once the hand is back.
		const gives = act?.done && (act.to === 'throw' || 'put' in act.to);
		const up = pack.torch && !busy && !gives && (act !== null || !taken());
		out = Math.min(1, Math.max(0, out + (up ? dt : -dt) * COMES));
		torch.lit = Math.min(1, Math.max(0, torch.lit + (pack.torch && game.life.dead === null ? dt : -dt) * 4));
		torch.out = act ? 0 : out;
		const heats = game.blocking && hands.armed && !hands.pole && torch.out === 1 && !hands.move;
		under = Math.min(1, Math.max(0, under + (heats ? dt : -dt) * 5));
		game.heating = heats && under === 1;
		const pose = out > 0 ? { pose: mixed(under), out } : null;
		[hands.holds, hands.bears] = right ? [null, pose] : [pose, null];
		held.visible = out > 0;
		if (held.visible) {
			arm.grip.updateWorldMatrix(true, false);
			arm.grip.getWorldPosition(grip);
			arm.grip.getWorldQuaternion(own);
			palm.set(right ? -1 : 1, 0, 0).applyQuaternion(own);
			const stem = new Vector3(0, 1, 0).applyQuaternion(own);
			held.quaternion.copy(facing(new Vector3(0, 0, -1).applyQuaternion(own), stem));
			// Whatever else the hand is at, it drops out of sight, and is at the belt meanwhile.
			held.position.copy(grip).addScaledVector(palm, 0.004).addScaledVector(stem, HELD * THIN).setY(grip.y + stem.y * HELD * THIN - RISE * (1 - out) ** 2);
		}
		shine(game, held.visible ? out : 0);
	};
}
