import { Vector3 } from 'three';
import { GIRTH, type Foe } from '../foe';
import { Enemy, Struck, entry, foes, seen, targets, type Game, type System } from '../game';
import { touched } from '../limbs';
import { chip } from '../strike';
import { LED } from '../walker';
import { type Prop, PROPS } from '../props';
import { batter } from '../wreck';
import { near, smash } from './heaps';
import { DOWN as LOWEST } from './input';

/** When the knee is up, when the foot lands, when it comes back, and when it is down, in seconds. */
const [KNEE, LANDS, BACK, DOWN] = [0.2, 0.31, 0.4, 0.78];
/** How long a kick that lands is stopped by it. */
const STOP = 0.06;
/** How far from what is kicked the player stands, and how far off it can be to be stepped in to, in metres. */
const STANCE = 0.72;
const NEAR = 1.2;
/** The nearest to a wall there is room to kick it from: closer, they step back. */
const ROOM = 0.62;
/** How much of their walk is left on one leg, how fast the kick itself carries someone walking into it, and how far the other knee gives. */
const PLANTED = 0.12;
const LUNGE = 1.5;
const SINK = 0.05;
/** How high it lands on someone or a door, and on a thing as low as a crate. */
const HIGH = 1.22;
const LOW = 0.7;
/** How high it lands on a heap of bones. */
const HEAPED = 0.3;
/** How many sword blows' worth of push it has. */
const FORCE = 2.4;
/** The hips, in radians to the left: drawn back to the right with the knee, then driven through. */
const HIPS = [-0.5, 0.45];
/** The view with them, and how far down and over it goes. */
const VIEW = [-0.1, 0.06];
const NOD = { high: 0.18, low: 0.5 };
const ROLL = [-0.05, 0.035];

const UP = new Vector3(0, 1, 0);
const ease = (t: number) => t * t * (3 - 2 * t);
const part = (t: number, from: number, to: number) => ease(Math.min(1, Math.max(0, (t - from) / (to - from))));

type Mark = { door: Prop } | { prop: Prop } | { foe: Foe } | null;

/** What a kick would be at, the way to it, and how far it is. */
export function aim(game: Game): { mark: Mark; into: Vector3; far: number } {
	const { feet, me, warren } = game;
	const look = new Vector3(-Math.sin(me.yaw), 0, -Math.cos(me.yaw));
	const way = (to: { x: number; z: number }) => new Vector3(to.x - feet.x, 0, to.z - feet.z);

	const best = { mark: null as Mark, into: look, far: STANCE + NEAR };
	for (const foe of foes(game).map((e) => Enemy[e])) {
		const to = way(foe.at);
		const far = to.length() - GIRTH / 2;
		if (foe.fallen || far >= best.far || to.normalize().dot(look) < 0.8 || !seen(game, foe.middle)) continue;
		Object.assign(best, { mark: { foe }, into: to, far });
	}
	const door = entry(game, best.far);
	if (door && !warren.swung(door)) {
		const off = door.turned ? feet.x - door.x : feet.z - door.z;
		const on = -Math.sign(off) || 1;
		Object.assign(best, { mark: { door }, into: door.turned ? new Vector3(on, 0, 0) : new Vector3(0, 0, on), far: Math.abs(off) });
	}
	const prop = game.outside ? null : warren.ahead(feet, me.yaw, best.far);
	if (prop && prop.kind !== 'door') {
		const to = way(prop);
		Object.assign(best, { mark: { prop }, far: to.length() - PROPS[prop.kind].w / 2, into: to.normalize() });
	}
	return best;
}

/** A kick with the right foot, at whatever is in front: it opens doors, breaks things and drives foes back. */
export function kicks(game: Game): System {
	const { feet, keys, legs, me, warren } = game;
	const { camera } = game.stage;
	let kick: { into: Vector3; mark: Mark; high: number; room: number; t: number; landed: boolean; lunge: boolean } | null = null;

	const way = (to: { x: number; z: number }) => new Vector3(to.x - feet.x, 0, to.z - feet.z);

	/** How far it is to whatever of the level is in the foot's way. */
	function wall({ into, high }: { into: Vector3; high: number }): number {
		const hip = new Vector3(feet.x, feet.y + high, feet.z);
		const side = into.clone().cross(UP).multiplyScalar(0.12);
		const far = [-1, 0, 1].map((k) => {
			const from = hip.clone().addScaledVector(side, k);
			return game.ground.struck(from, from.clone().addScaledVector(into, STANCE + 0.3))?.at.distanceTo(from) ?? Infinity;
		});
		return Math.min(...far);
	}

	function land(sole: Vector3): boolean {
		const { mark, into } = kick!;
		if (mark && 'door' in mark) {
			warren.push(mark.door, feet, true);
			return true;
		}
		if (mark && 'prop' in mark) {
			if (!warren.standing(mark.prop)) return false;
			batter(game, mark.prop, sole.clone(), into);
			return true;
		}
		const knee = sole.clone().addScaledVector(into, -0.5);
		const toe = sole.clone().addScaledVector(into, 0.25);
		const heap = game.outside ? null : near(game, into, STANCE + 0.3);
		if (heap) smash(game, heap, into);
		let hit = !!heap;
		for (const foe of targets(game).map((e) => Struck[e])) {
			const on = touched(knee, toe, 0.12, foe.limbs);
			if (!on || game.ground.struck(camera.position, on.at)) continue;
			foe.hit(into, FORCE, on.at);
			if (!foe.bleeds) chip(game, foe, on.at, into);
			hit = true;
		}
		return hit;
	}

	return (dt) => {
		if (game.kick && !kick && !game.led && !game.rolls && feet.grounded) {
			const { mark, into, far } = aim(game);
			kick = { mark, into, high: mark && 'prop' in mark ? Math.min(LOW, PROPS[mark.prop.kind].h * 0.7) : !mark && near(game, into, STANCE + 0.3) ? HEAPED : HIGH, room: Math.min(STANCE, far), t: 0, landed: false, lunge: !mark && (keys.has('KeyW') || keys.has('ArrowUp')) };
		}
		game.kick = false;
		if (!kick) return;
		const { into, mark, high } = kick;
		const t = (kick.t += game.stopped > 0 && kick.landed ? dt * 0.15 : dt);
		if (t >= DOWN) {
			legs.twist = game.sink = 0;
			game.pace = 1;
			return void (kick = legs.kick = null);
		}
		if (mark && !kick.landed) {
			const far = 'door' in mark ? Math.abs(mark.door.turned ? feet.x - mark.door.x : feet.z - mark.door.z) : 'foe' in mark ? way(mark.foe.at).length() - GIRTH / 2 : way(mark.prop).length() - PROPS[mark.prop.kind].w / 2;
			kick.room = Math.min(STANCE, far);
			// Stepping in to it; a step no longer than that takes the player nowhere they did not ask to go.
			game.led = into.clone().multiplyScalar(Math.min(LED * 1.2, Math.max(0, far - STANCE) / Math.max(dt, LANDS - t)));
		} else if (kick.landed) kick.room = Math.min(STANCE, kick.room + 3 * dt);
		const gap = !mark || 'foe' in mark ? wall(kick) : Infinity;
		kick.room = Math.min(kick.room, gap);
		if (gap < ROOM) game.led = into.clone().multiplyScalar(-Math.min(LED, (ROOM - gap) / Math.max(dt, KNEE - t)));
		else if (kick.lunge && t > KNEE * 0.6 && t < LANDS && gap > STANCE + 0.1) game.led = into.clone().multiplyScalar(LUNGE);

		const [up, out, back, down] = [part(t, 0, KNEE), part(t, KNEE, LANDS), part(t, BACK, BACK + 0.16), part(t, BACK + 0.08, DOWN)];
		const twist = ([right, left]: number[]) => (right * up + (left - right) * out) * (1 - down);
		legs.twist = twist(HIPS);
		game.pace = 1 - (1 - PLANTED) * part(t, 0, KNEE * 0.7) * (1 - part(t, BACK + 0.1, DOWN));
		game.sink = SINK * up * (1 - 0.6 * out) * (1 - down);
		game.jolt.set(Math.max(-(high < HIGH ? NOD.low : NOD.high) * up * (1 - down), Math.min(0, LOWEST - me.pitch)) + (kick.landed ? 0.05 * Math.exp((LANDS - t) * 14) : 0), twist(VIEW), twist(ROLL));

		// The knee comes up outside, and the foot goes in across to the middle.
		const right = into.clone().cross(UP);
		const body = new Vector3(feet.x, feet.y, feet.z);
		const knee = body.clone().addScaledVector(right, 0.2).addScaledVector(into, Math.min(0.28, kick.room - 0.2)).setY(feet.y + Math.min(0.72, high));
		const sole = body.clone().addScaledVector(right, 0.06).addScaledVector(into, kick.room - 0.12).setY(feet.y + high);
		legs.kick = { at: knee.lerp(sole, out * (1 - back)), ahead: into, out: up * (1 - down) };
		if (t >= LANDS && !kick.landed) {
			kick.landed = true;
			if (land(sole) || gap < STANCE + 0.02) game.stopped = STOP;
		}
	};
}
