import { Ray, Vector3 } from 'three';
import type { Spot } from './dungeon';
import { GIRTH, REACH } from './foe';
import type { Limb } from './limbs';
import { type Prop, PROPS } from './props';
import type { Warren } from './warren';

/** How far past its middle the view may go and still be on a thing as small as a jug, in metres. */
const SMALL = 0.2;
/** How far behind the face of what it stands on or in, in metres. */
const DEEP = 0.3;

/** How high the middle of a heap of bones is, how far from it the view may pass, and how far from its middle it lies on the floor, in metres. */
const HEAP = { high: 0.12, near: 0.2, wide: 0.42 };

const ray = new Ray();
const on = new Vector3();

/** The heap of bones in the middle of the view that a sword would reach; `seen` says whether there is a wall before a place. */
export function heaped<H extends Spot>(eye: Vector3, look: Vector3, heaps: H[], seen: (at: Vector3) => boolean): H | null {
	ray.set(eye, look);
	const down = look.y < 0 ? ray.at((HEAP.high - eye.y) / look.y, new Vector3()) : null;
	const off = ({ x, z }: Spot) => Math.min(ray.distanceToPoint(on.set(x, HEAP.high, z)) / HEAP.near, down ? Math.hypot(down.x - x, down.z - z) / HEAP.wide : Infinity);
	const all = heaps.filter((h) => Math.hypot(h.x - eye.x, h.z - eye.z) < REACH + HEAP.wide && off(h) < 1 && seen(new Vector3(h.x, 0.35, h.z)));
	return all.sort((a, b) => off(a) - off(b))[0] ?? null;
}

/** How far to the side of someone the view may pass and still be on them, in metres. */
const BESIDE = 0.35;

/** Whoever is nearest in the middle of the view, no further than `most`: anywhere from head to foot will do, so only the way round counts, but for one that hangs over the way. */
export function faced<T extends { at: Vector3; middle: Vector3; fallen: unknown; hangs?: boolean }>(eye: Vector3, look: Vector3, all: readonly T[], most: number, seen: (at: Vector3) => boolean): T | null {
	ray.set(eye, look);
	let [best, least]: [T | null, number] = [null, most];
	for (const one of all) {
		if (one.fallen) continue;
		const { middle } = one;
		const [x, z] = [one.at.x - eye.x, one.at.z - eye.z];
		const far = Math.hypot(x, z);
		const off = one.hangs ? ray.distanceToPoint(middle) : Math.abs(x * -look.z + z * look.x) / Math.hypot(look.x, look.z);
		if (far > least || x * look.x + z * look.z < 0 || off > BESIDE || !seen(middle)) continue;
		[best, least] = [one, far];
	}
	return best;
}

/** How far from the middle of a fern the view may pass, and how high that is, in metres. */
const FERN = { near: 0.2, high: 0.15 };

/** The fern in the middle of the view, near enough to reach; `seen` says whether there is a wall before a place. */
export function sprig<F extends { at: Spot }>(eye: Vector3, look: Vector3, ferns: F[], seen: (at: Vector3) => boolean): F | null {
	ray.set(eye, look);
	const middle = ({ at }: F) => new Vector3(at.x, FERN.high, at.z);
	const all = ferns.filter((f) => ray.distanceToPoint(middle(f)) < FERN.near && seen(middle(f)));
	return all.sort((a, b) => ray.distanceToPoint(middle(a)) - ray.distanceToPoint(middle(b)))[0] ?? null;
}

/** The breakable thing in the very middle of the view that a sword would reach, unless one of `limbs` is before it. */
export function eyed(eye: Vector3, look: Vector3, warren: Warren, limbs: Limb[]): Prop | null {
	ray.set(eye, look);
	const face = warren.footing.struck(eye, ray.at(REACH + 1, new Vector3()));
	const far = face?.at.distanceTo(eye) ?? REACH + 1;
	const reached = (p: Prop) => {
		const at = warren.facing(p, eye);
		return PROPS[p.kind].blows > 0 && warren.standing(p) && Math.hypot(at.x - eye.x, at.z - eye.z) < REACH + Math.max(GIRTH, PROPS[p.kind].w / 2 + 0.06);
	};
	const middle = (p: Prop) => new Vector3(p.x, p.y! + PROPS[p.kind].h / 2, p.z);
	const small = warren.props(eye, 3).find((p) => p.on && reached(p) && ray.distanceToPoint(middle(p)) < SMALL && middle(p).distanceTo(eye) < far + DEEP);
	const prop = small ?? (face?.of && reached(face.of) ? face.of : null);
	if (!prop) return null;
	const hidden = limbs.some((l) => {
		l.follow();
		return ray.distanceSqToSegment(l.a, l.b, on) < l.r ** 2 && on.distanceTo(eye) - l.r < far;
	});
	return hidden ? null : prop;
}
