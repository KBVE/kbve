import { BoxGeometry, Mesh, MeshBasicMaterial, Vector3, type BufferGeometry } from 'three';
import { facing } from '../arms';
import type { Game, System } from '../game';
import { DRAWS, HIP, SHEATHES, blend, type Aim } from '../moves';
import { BAR } from '../joinery';
import { LEAF, type Prop, THICK } from '../props';
import { LED } from '../walker';
import { GRASPS, RISES, full as laden, gripper } from './grip';

/** How a hand takes a leaf: flat on it, by the bar on its near side, or by the far bar and then the near one as it comes round. */
type Hold = 'push' | 'bar' | 'both';
/** How near where they would stand to open or to shut a door someone must be, in metres. An open leaf is further in. */
const NEAR = 1.2;
const NEAR_OPEN = 1.6;
/** Where that is from what they hold: this far back from it, and this far to the right of what the left hand has. */
const BACK = { push: 0.52, bar: 0.42 };
const RIGHT = 0.3;
/** The longest a step in may take, and how long a door takes to shut, in seconds. */
const GIVES_UP = 0.9;
const SHUTS = { bar: 0.75, both: 1.1 };
/** When in a door's shutting the hand changes bars, as shares of it. */
const CHANGES = [0.22, 0.5];
/** How far back toward the player the hand comes to pass the leaf's edge, in metres. */
const ROUND = 0.1;
/** How long a hand stays on a door it has pushed. */
const SHOVES = 0.14;
/** Where on a leaf it is pushed: how far in from its free edge, and how high. */
const IN = 0.3;
const HEIGHT = 1.4;
/** How high a hand takes a bar: near its top, where it is seen. */
const HELD = BAR.y + 0.1;
/** How far over the fingers lean toward the door, as a share of their length. */
const LEAN = 0.65;
/** From the wrist to the middle of the palm: along the knuckles, and out to the skin. */
const ALONG = 0.085;
const SKIN = 0.025;

const UP = new Vector3(0, 1, 0);
const ease = (t: number) => t * t * (3 - 2 * t);

/** A door taken by a leaf: the way through it, which face the hand is on, and how. */
interface Grab {
	door: Prop;
	leaf: Mesh;
	into: Vector3;
	face: number;
	hold: Hold;
	/** Which hand takes it: the right, if the left has something in it. */
	right: boolean;
}

/** The way through a door from where the player is, or looks from if they are in it. */
function through({ feet, me }: Game, door: Prop): Vector3 {
	const off = door.turned ? feet.x - door.x : feet.z - door.z;
	const look = door.turned ? -Math.sin(me.yaw) : -Math.cos(me.yaw);
	const way = Math.sign(Math.abs(off) > 0.5 ? -off : look) || 1;
	return door.turned ? new Vector3(way, 0, 0) : new Vector3(0, 0, way);
}

/** What is held of a leaf, in its own space. `over` is how far the hand has gone from the far bar to the near one. */
const grip = (hold: Hold, face: number, over: number) =>
	hold === 'push' ? new Vector3(LEAF - IN, HEIGHT, (face * THICK) / 2) : new Vector3(LEAF - BAR.in, HELD, face * BAR.off * (hold === 'both' ? over * 2 - 1 : 1));

/** From the player to where they would stand to hold that. */
function short({ feet }: Game, { leaf, into, hold, face, right }: Grab, over = 0): Vector3 {
	leaf.updateWorldMatrix(true, false);
	const aside = into.clone().cross(UP);
	return leaf.localToWorld(grip(hold, face, over)).addScaledVector(into, -BACK[hold === 'push' ? 'push' : 'bar']).addScaledVector(aside, right ? -RIGHT : RIGHT).sub(feet).setY(0);
}

/** How the player's hand would take a door from where they are, by the leaf on its side, or null if it is out of reach. */
export function grab(game: Game, door: Prop): Grab | null {
	const { chambers, pack, warren } = game;
	const into = through(game, door);
	const right = pack.torch || pack.bow || pack.shield !== null;
	const toward = UP.clone().cross(into).multiplyScalar(right ? -1 : 1);
	const [a, b] = chambers.leaves(door);
	if (!a) return null;
	const leaf = a.getWorldPosition(new Vector3()).dot(toward) > b.getWorldPosition(new Vector3()).dot(toward) ? a : b;
	const swung = warren.swung(door) * (door.turned ? into.x : into.z);
	const hold = !swung ? 'push' : swung < 0 ? 'both' : 'bar';
	leaf.updateWorldMatrix(true, false);
	// The face toward the player once it is shut, which is the one its bar is pulled by.
	const turn = new Vector3(0, 0, 1).applyQuaternion(leaf.parent!.getWorldQuaternion(leaf.quaternion.clone())).dot(into);
	const face = leaf.position.x < 0 ? -Math.sign(turn) : Math.sign(turn);
	const it: Grab = { door, leaf, into, face, hold, right };
	return short(game, it).length() <= (swung ? NEAR_OPEN : NEAR) ? it : null;
}

/** Opens and shuts doors by hand. The door moves when it is met. */
export function doors(game: Game): System {
	const { feet, hands, warren } = game;
	const { camera, near, spread } = game.stage;
	/** `t` is since the last step of it began: walking in, then moving the door, then letting go. `shut` is how far the hand is closed, `over` as for `grip`. */
	let reach: (Grab & { step: 'in' | 'move' | 'off'; t: number; out: number; shut: number; over: number }) | null = null;
	const { within, barred: round } = gripper(game);
	/** The right hand at it, and how far that has got with the sword, if it had one: it goes to the hip first, and there again after. */
	const mine = { aim: (): Aim => (sword ? blend(hands.right.aim(HIP), on(reach!), ease(reach!.out)) : on(reach!)), out: 0 };
	let sword: { t: number; drawn: boolean } | null = null;

	// Hands are drawn over the room, so the leaf one holds is put among them, unseen, to hide the fingers behind it.
	const hides = new Mesh<BufferGeometry, MeshBasicMaterial>(new BoxGeometry(), new MeshBasicMaterial({ colorWrite: false }));
	hides.renderOrder = -1;
	hides.frustumCulled = hides.matrixAutoUpdate = hides.matrixWorldAutoUpdate = hides.visible = false;
	hides.onBeforeRender = () => void (reach && hides.matrixWorld.copy(camera.matrixWorld).invert().multiply(reach.leaf.matrixWorld));
	near.add(hides);

	const busy = () => hands.holding || hands.move?.name === 'cast';

	/** The hand on a leaf as it stands, in the hands' own space. */
	function on({ leaf, face, hold, shut, over, right }: NonNullable<typeof reach>): Aim {
		leaf.updateWorldMatrix(true, false);
		if (hold === 'push') return flat(leaf, face, right);
		if (hold === 'bar') return barred(leaf, face, shut, right);
		const by = blend(barred(leaf, -face, shut, right), barred(leaf, face, shut, right), over);
		const way = Math.sin(Math.PI * over);
		by.at.z += ROUND * way;
		by.curl *= 1 - 0.7 * way;
		return by;
	}

	/** The hand round a leaf's bar. */
	const barred = (leaf: Mesh, face: number, shut: number, right: boolean): Aim => round(leaf.localToWorld(grip('bar', face, 0)), new Vector3(0, 0, -face).transformDirection(leaf.matrixWorld), shut, right);

	/** The hand flat on a leaf. */
	function flat(leaf: Mesh, face: number, right: boolean): Aim {
		const turn = camera.quaternion.clone().invert();
		const at = leaf.localToWorld(grip('push', face, 0));
		const palm = new Vector3(0, 0, -face).transformDirection(leaf.matrixWorld);
		// Bent back as far as a hand flat on a door is, a wrist has no one way to turn, and it snaps about.
		const point = UP.clone().addScaledVector(palm, LEAN);
		point.add(new Vector3(right ? -0.25 : 0.25, 0, 0).applyQuaternion(camera.quaternion)).normalize();
		for (const v of [point, palm]) v.applyQuaternion(turn);
		camera.worldToLocal(at);
		// An open leaf can be right beside the player; the hand goes toward it no further than is seen.
		at.setZ(Math.min(at.z, -0.42));
		at.setX(Math.min(-at.z * 0.7, Math.max(at.z * 0.7, at.x)));
		at.x /= spread;
		at.y /= spread;
		const back = point.clone().multiplyScalar(-ALONG).addScaledVector(palm, -SKIN);
		return { at: within(at, back, right), turn: facing(point, palm), curl: 0.06 };
	}

	/** Lets go wherever it has got to. */
	function stop(): void {
		if (hands.works === mine) hands.works = null;
		else if (!reach?.right) hands.touch = null;
		if (sword) game.shield.sheathed = false;
		reach = sword = null;
	}

	/** Has the right hand put its sword away, and returns whether it is free. */
	function sheathes(dt: number): boolean {
		if (!sword || sword.drawn) return true;
		sword.t += dt;
		mine.out = Math.min(1, sword.t / SHEATHES);
		if (mine.out < 1) return false;
		return (sword.drawn = game.shield.sheathed = true);
	}

	/** Brings the hand back to where it was, with the sword if it had one. Returns whether it is there. */
	function back(dt: number): boolean {
		game.shield.sheathed = false;
		mine.out = Math.max(0, mine.out - dt / DRAWS);
		return !mine.out;
	}

	function reaching(dt: number): void {
		game.led = null;
		if (reach && game.life.dead !== null) stop();
		hides.visible = !!reach && reach.hold !== 'push';
		if (!reach) return;
		const { door, hold } = reach;
		hides.geometry = reach.leaf.geometry;
		const next = (step: 'move' | 'off') => Object.assign(reach!, { step, t: 0 });
		const free = !reach.right || sheathes(dt);
		if (free || reach.step !== 'in') reach.t += dt;
		const way = short(game, reach, reach.over);
		const far = way.length();
		if (reach.step !== 'off' && (reach.step === 'in' || hold !== 'push')) game.led = way.multiplyScalar(Math.min(1 / dt, LED / Math.max(far, 1e-6)));
		if (reach.step === 'in') {
			if (far < 0.04 && reach.out >= 1 && (hold === 'push' || reach.shut >= 1)) {
				next('move');
				if (hold === 'push') warren.push(door, feet);
			} else if (reach.t > GIVES_UP) next('off');
		} else if (reach.step === 'move') {
			if (hold === 'push' ? reach.t > SHOVES : !warren.swung(door)) next('off');
			else if (hold !== 'push') {
				const gone = Math.min(1, reach.t / SHUTS[hold]);
				warren.hold(door, 1 - ease(gone));
				if (hold === 'both') reach.over = ease(Math.min(1, Math.max(0, (gone - CHANGES[0]) / (CHANGES[1] - CHANGES[0]))));
				if (gone >= 1) warren.push(door, feet);
				// Someone held up in the doorway cannot shut it on themselves.
				if (reach.t >= SHUTS[hold] * 2 && warren.swung(door)) {
					warren.letGo(door);
					next('off');
				}
			}
		}
		const up = free && reach.step !== 'off' && far < 0.8;
		reach.out = Math.min(1, Math.max(0, reach.out + (up ? dt : reach.step === 'off' ? -dt : 0) / RISES));
		reach.shut = Math.min(1, Math.max(0, reach.shut + (reach.step === 'off' ? -dt : reach.out >= 1 ? dt : 0) / GRASPS));
		if (reach.right) {
			if (reach.step === 'off' && !reach.out && back(dt)) return stop();
			if (!sword) mine.out = reach.out;
			hands.works = mine;
			return;
		}
		if (reach.step === 'off' && reach.out === 0) return stop();
		const held = reach;
		hands.touch = { aim: () => on(held), out: reach.out };
	}

	return (dt) => {
		const { asked } = game;
		game.asked = null;
		const full = laden(game);
		// The blow the right hand is at is seen to its end first.
		if (asked && full && !reach && !busy() && hands.move) game.asked = asked;
		else if (asked && !(full && hands.works) && (!reach || (reach.step === 'off' && !reach.right))) {
			// With a spell in the hand, a foot does.
			if (!busy()) {
				const it = grab(game, asked);
				if (it?.right && hands.armed) sword = { t: 0, drawn: false };
				if (it) reach = { ...it, step: 'in', t: 0, out: 0, shut: 0, over: 0 };
			} else if (!warren.swung(asked)) game.kick = true;
		}
		reaching(dt);
		// Ahead of the hands, or one on a leaf would trail it by a frame.
		game.chambers.turn(dt);
	};
}
