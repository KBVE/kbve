import { Vector3, Vector4, type Color, type Vector2 } from 'three';
import { CASTERS, LAMPS, scene as shared } from './psx';

/** How long the light of a place that was left stays on the hands, in seconds. */
const LASTS = 0.9;

interface Lamp {
	at: Vector4;
	color: Vector3;
}

/** The light on the hands: what they share with every surface of a place but the fog. */
interface Light {
	ambient: Color;
	gleam: Color;
	grade: Color;
	tone: Vector2;
	lamps: Lamp[];
}

/** The light there is now, as what is shared has it. */
const held = (): Light => ({
	ambient: shared.uAmbient.value.clone(),
	gleam: shared.uGleam.value.clone(),
	grade: shared.uGrade.value.clone(),
	tone: shared.uTone.value.clone(),
	lamps: shared.uLamps.value.map((at, i) => ({ at: at.clone(), color: shared.uLampColors.value[i].clone() })),
});

function put({ ambient, gleam, grade, tone, lamps }: Light): void {
	shared.uAmbient.value.copy(ambient);
	shared.uGleam.value.copy(gleam);
	shared.uGrade.value.copy(grade);
	shared.uTone.value.copy(tone);
	lamps.forEach(({ at, color }, i) => {
		shared.uLamps.value[i].copy(at);
		shared.uLampColors.value[i].copy(color);
	});
}

/** How much a lamp gives somewhere. */
function gives({ at, color }: Lamp, { x, y, z }: Vector3): number {
	const near = Math.max(0, 1 - Math.hypot(at.x - x, at.y - y, at.z - z) / Math.max(at.w, 0.001));
	return (color.x + color.y + color.z) * near * near;
}

/** The light of two places at once, the second by `much`, 0 to 1. The second's first lamps keep their places, for the shadows go by those; of the rest, those that give most by the `eye` are kept. */
export function mixed(was: Light, now: Light, much: number, eye: Vector3): Light {
	const by = (l: Lamp, n: number): Lamp => ({ at: l.at, color: l.color.clone().multiplyScalar(n) });
	const own = now.lamps.map((l) => by(l, much));
	const rest = [...own.slice(CASTERS), ...was.lamps.map((l) => by(l, 1 - much))].sort((a, b) => gives(b, eye) - gives(a, eye));
	return {
		ambient: was.ambient.clone().lerp(now.ambient, much),
		gleam: was.gleam.clone().lerp(now.gleam, much),
		grade: was.grade.clone().lerp(now.grade, much),
		tone: was.tone.clone().lerp(now.tone, much),
		lamps: [...own.slice(0, CASTERS), ...rest].slice(0, LAMPS),
	};
}

/** Takes the hands from the light of one place into that of another, as eyes would, when the rest changes at once. */
export class Passing {
	private was: Light | null = null;
	private since = 0;

	private much(): number {
		const t = Math.min(1, Math.max(0, (shared.uNow.value - this.since) / LASTS));
		return t * t * (3 - 2 * t);
	}

	/** Call it while the place that is left is still in use. `map` says where what is there would be in the next, and `eye` is where the player's is. */
	begin(map: (at: Vector3) => Vector3, eye: Vector3): void {
		const much = this.was ? this.much() : 1;
		const light = this.was ? mixed(this.was, held(), much, eye) : held();
		// The fires that always burn there are not the next place's, so on the hands they go on as lamps.
		const { uHearths, uHearthCount, uHearthLight } = shared;
		if (uHearthLight.value.x > 0) light.lamps.push(...uHearths.value.slice(0, uHearthCount.value).map((at) => ({ at: at.clone(), color: uHearthLight.value.clone().multiplyScalar(much) })));
		for (const { at } of light.lamps) {
			const { x, y, z } = map(new Vector3(at.x, at.y, at.z));
			at.set(x, y, z, at.w);
		}
		[this.was, this.since] = [light, shared.uNow.value];
	}

	/** Draws the hands in the light they are in. */
	draw(eye: Vector3, draw: () => void): void {
		const much = this.was ? this.much() : 1;
		if (much >= 1) this.was = null;
		if (!this.was) return draw();
		const now = held();
		const { w } = shared.uGlimmerAt.value;
		put(mixed(this.was, now, much, eye));
		shared.uGlimmerAt.value.w = w * much;
		const hearth = shared.uHearthLight.value.clone();
		shared.uHearthLight.value.multiplyScalar(much);
		draw();
		put(now);
		shared.uGlimmerAt.value.w = w;
		shared.uHearthLight.value.copy(hearth);
	}
}
