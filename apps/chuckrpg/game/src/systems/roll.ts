import { Vector3, type AnimationClip } from 'three';
import type { Game, System } from '../game';
import { COSTS, LONG, much, pace, slips, toward, type Dodge } from '../roll';
import { RUN } from '../walker';
import { wading } from '../water';
import { DOWN } from './input';

/** How long a press is kept, in seconds. */
const KEPT = 0.25;
/** Where the hips are in the clips as someone stands, in centimetres, and how much of their way down and up the eyes go along with. */
const STANDS = 93;
const FOLLOWS: Record<Dodge, number> = { roll: 0.011, leap_back: 0.004, leap_left: 0.004, leap_right: 0.004 };
/** How far the view goes down with a roll, and over with a leap aside, in radians. */
const NOD = 0.55;
const TILT = 0.07;
/** Water this slow to wade is too deep for it. */
const SHALLOW = 0.75;
/** How fast someone falls before it is over, in metres a second. */
const FALLS = -2.5;

/** How high the hips are in a clip, `t` seconds in, in centimetres. */
function hips(clip: AnimationClip): (t: number) => number {
	const { times, values } = clip.tracks.find((t) => t.name === 'pelvis.position')!;
	return (t) => {
		const i = Math.max(1, times.findIndex((x) => x >= t));
		const k = Math.min(1, Math.max(0, (t - times[i - 1]) / (times[i] - times[i - 1])));
		return values[i * 3 - 2] + (values[i * 3 + 1] - values[i * 3 - 2]) * k;
	};
}

/** Whether the player could roll now. */
export function able(game: Game): boolean {
	const { aims, dig, energy, feet, hands, legs, life, shield } = game;
	const { move } = hands;
	return (
		feet.grounded && life.dead === null && !game.rides && !game.led && !game.carries && !legs.kick && !legs.stoops && !dig.out && !shield.busy && !hands.works && !hands.touch && !hands.holding && !hands.gathers &&
		// Out of the way back from a blow, but not out of the blow.
		(!move || (move.name === 'swing' && move.t >= move.plan.open)) && aims.archer.phase === 'rest' && energy.now >= COSTS && wading(feet.level.wade?.(feet) ?? 0) > SHALLOW
	);
}

/** The player rolls out of the way, or leaps back or aside. */
export function rolling(game: Game): System {
	const { feet, hands, jolt, keys, legs, life, me } = game;
	const at = Object.fromEntries((['roll', 'leap_back', 'leap_left', 'leap_right'] as const).map((d) => [d, hips(game.figures.clip(d))])) as Record<Dodge, (t: number) => number>;
	const held = (...codes: string[]) => (codes.some((c) => keys.has(c)) ? 1 : 0);
	let asked = 0;

	function begin(): void {
		const [left, ahead] = [held('KeyA', 'ArrowLeft') - held('KeyD', 'ArrowRight'), held('KeyW', 'ArrowUp') - held('KeyS', 'ArrowDown')];
		// With no way asked for they leap back.
		const off = left || ahead ? Math.atan2(left, ahead) : Math.PI;
		const yaw = me.yaw + off;
		game.rolls = { kind: toward(off), way: new Vector3(-Math.sin(yaw), 0, -Math.cos(yaw)), yaw, t: 0 };
		game.energy.spend(COSTS);
		game.blocking = false;
		hands.move = null;
	}

	function over(): void {
		game.rolls = legs.rolls = null;
		game.sink = hands.tucked = 0;
		life.slips = false;
		if (keys.has('Block')) game.blocking = (hands.armed && hands.pole !== 'wand') || game.pack.shield !== null;
	}

	return (dt) => {
		asked = game.dodges ? KEPT : asked - dt;
		game.dodges = false;
		if (asked > 0 && !game.rolls && able(game)) {
			asked = 0;
			begin();
		}
		const { rolls } = game;
		if (!rolls) return void ((legs.rolls || life.slips) && over());
		const t = (rolls.t += dt);
		if (t >= LONG || life.dead !== null || feet.rise < FALLS) return over();
		const { kind, way, yaw } = rolls;
		const share = much(t);
		life.slips = slips(t);
		game.led = { x: way.x * RUN * pace(t), z: way.z * RUN * pace(t) };
		game.sink = (STANDS - at[kind](t)) * FOLLOWS[kind] * share;
		hands.tucked = share;
		legs.rolls = { kind, t, much: share, yaw: kind === 'roll' ? yaw : null };
		const nod = kind === 'roll' ? NOD * Math.sin(Math.PI * Math.min(1, t / (LONG * 0.8))) : 0;
		jolt.set(Math.max(-nod, Math.min(0, DOWN - me.pitch)), 0, kind === 'leap_left' ? TILT * share : kind === 'leap_right' ? -TILT * share : 0);
	};
}
