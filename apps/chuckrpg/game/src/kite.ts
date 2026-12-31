import { BufferAttribute, BufferGeometry, DynamicDrawUsage, Group, MathUtils, Matrix4, Mesh, Vector3, type Material } from 'three';
import { inked, type Ink } from './gear';
import MADE from './kites.json';
import type { Ref } from './pack';

/** What each kite's ribbons are of, its bows, how many of those a tail has, how many pieces long it is and how wide, in metres, and how much it swings about beside the others. */
const TRIMS = {
	'red-kite': { ribbon: 'linen', bows: [['red', 'gold'], ['gold', 'red'], ['linen', 'red']], count: 6, pieces: 16, wide: 0.02, swings: 1 },
	'blue-kite': { ribbon: 'red', bows: [], count: 0, pieces: 7, wide: 0.05, swings: 1.9 },
	'yellow-kite': { ribbon: 'red', bows: [], count: 0, pieces: 19, wide: 0.075, swings: 0.6 },
} as const satisfies Partial<Record<Ref, { ribbon: Ink; bows: readonly (readonly [Ink, Ink])[]; count: number; pieces: number; wide: number; swings: number }>>;
export type KiteRef = keyof typeof TRIMS;
export const KITES = Object.keys(TRIMS) as KiteRef[];
export const isKite = (ref: string | undefined): ref is KiteRef => !!ref && ref in TRIMS;

/** Corners in millimetres, and three of them for each triangle of a colour: `thin` ones are cloth, seen from both sides. */
interface Sewn {
	at: number[];
	thin: Partial<Record<string, number[]>>;
	solid: Partial<Record<string, number[]>>;
}
const SEWN = MADE as unknown as Record<KiteRef, Sewn & { tow: number[]; feet: number[][] }> & { bow: Sewn };
const metres = ([x, y, z]: number[]) => new Vector3(x, y, z).divideScalar(1000);

/** The shape of what bake/kites.py sewed, cloth smooth and sticks with it, with `inks` for colours that it only names. */
function sewn({ at, thin, solid }: Sewn, inks: Partial<Record<string, Ink>> = {}): BufferGeometry {
	const spot = (i: number) => metres(at.slice(i * 3, i * 3 + 3));
	const [where, ways, uvs]: number[][] = [[], [], []];
	for (const [parts, cloth] of [[thin, true], [solid, false]] as const) {
		const normals = new Map<number, Vector3>();
		const faces = Object.entries(parts).flatMap(([ink, all]) => Array.from({ length: all!.length / 3 }, (_, f) => ({ ink: inks[ink] ?? (ink as Ink), of: all!.slice(f * 3, f * 3 + 3) })));
		for (const { of } of faces) {
			const [a, b, c] = of.map(spot);
			const way = b.sub(a).cross(c.sub(a));
			for (const i of of) normals.set(i, (normals.get(i) ?? new Vector3()).add(way));
		}
		for (const { ink, of } of faces)
			for (const back of cloth ? [false, true] : [false])
				for (const i of back ? [of[0], of[2], of[1]] : of) {
					const p = spot(i);
					where.push(p.x, p.y, p.z);
					ways.push(...normals.get(i)!.clone().normalize().multiplyScalar(back ? -1 : 1));
					uvs.push(...inked(ink, p.x / 2 + 0.5, p.y / 2 + 0.6));
				}
	}
	return new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(where), 3)).setAttribute('normal', new BufferAttribute(new Float32Array(ways), 3)).setAttribute('uv', new BufferAttribute(new Float32Array(uvs), 2));
}

/** A kite with its face toward +z and its nose up, from where its spars cross. */
export const kite = (ref: KiteRef): BufferGeometry => sewn(SEWN[ref]);

/** One as it lies about, its middle at the origin. */
export function folded(ref: KiteRef): BufferGeometry {
	const g = kite(ref).scale(0.215, 0.215, 0.215).rotateX(-0.95);
	g.computeBoundingBox();
	return g.translate(...g.boundingBox!.getCenter(new Vector3()).negate().toArray());
}

/** How much string is let out when nobody says, and the least and most there may be; how much is out as it goes up, and how fast it is let out and taken in, in metres and metres a second. */
export const STRING = 21;
export const STRINGS = [6, 45] as const;
const LEAST = 1.2;
const OUT = 4;
const IN = 9;
/** How much faster the air goes by it for one who tugs, in metres a second, and how much of the string that brings in. */
const TUGS = 3;
const DRAWS = 0.14;
/** How fast the air has to go past it to hold it up at all, and as high as it goes, in metres a second; and how high that is, as angles. */
const AIR = [0.3, 4];
const CLIMBS = [0.28, 1.02];
/** How fast it goes to where the wind would have it, and how far over the ground it stays, in metres. */
const FOLLOWS = 1.5;
const CLEARS = 1.4;
/** How far its string stays over a roof, and lies over one it comes down on, in metres; how steeply it goes up at most to clear one; which ways round one it may go, and how much going round costs beside going up, both as angles. */
const OVER = 0.6;
const LIES = 0.08;
/** How fast it is borne up over a roof it is drawn onto, in metres a second. */
const LIFTS = 6;
const STEEPEST = 1.38;
const ROUNDS = Array.from({ length: 17 }, (_, i) => (i - 8) * 0.18);
const TURNS = 0.6;
const STAYS = 0.25;
const BARRED = 5;
/** How far a string hangs under a straight line in no wind, for each metre of it, and how much less in the most. */
const SAGS = 0.055;
const TAUT = 0.035;
/** How often it looks for its way past the roofs, in seconds. */
const LOOKS = 0.2;

/** How steeply a string of `long` from `hand` has to go up toward `round` to clear all that `top` has in its way. */
export function clears(hand: Vector3, round: number, long: number, least: number, top: (x: number, z: number) => number): number {
	let up = least;
	for (let s = 0.5; s < (long + 1) * Math.cos(up); s += 0.75) up = Math.max(up, Math.atan2(top(hand.x + Math.cos(round) * s, hand.z + Math.sin(round) * s) + OVER - hand.y + 4 * SAGS * s * Math.max(0, 1 - s / (long * Math.cos(up))), s));
	return up;
}
/** How many pieces the string is drawn in, and how long each of a tail's is, in metres. */
const STEPS = 24;
const PIECE = 0.19;
/** How wide the string is, in metres; and how wide it and a tail are drawn at least for each metre they are off, so that they are seen from below. */
const THIN = 0.005;
const SEEN = 0.0016;

const UP = new Vector3(0, 1, 0);

/** Lays a string that would go through what `top` has in its way taut over that, from edge to edge. */
export function drape(line: Vector3[], top: (x: number, z: number) => number): void {
	const [from, to, last] = [line[0], line[line.length - 1], line.length - 1];
	const edges: [number, number][] = [];
	const p = new Vector3();
	for (let k = 1; k < last * 3; k++) {
		const [i, f] = [Math.floor(k / 3), (k % 3) / 3];
		const high = top(p.lerpVectors(line[i], line[Math.min(last, i + 1)], f).x, p.z) + LIES;
		// Borne at the points on both sides of it, as the string is straight between them.
		if (high > p.y) for (const at of [i, i + (f ? 1 : 0)]) if (at > 0 && at < last) edges.push([at, high]);
	}
	if (!edges.length) return;
	edges.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
	const over: [number, number][] = [];
	for (const e of [[0, from.y], ...edges, [last, to.y]] as [number, number][]) {
		// Whatever lies under the string between its neighbours does not bear it.
		for (let [a, b] = over.slice(-2); b && (b[0] === e[0] || (b[1] - a[1]) * (e[0] - a[0]) <= (e[1] - a[1]) * (b[0] - a[0])); [a, b] = over.slice(-2)) over.pop();
		over.push(e);
	}
	let n = 0;
	for (let i = 1; i < last; i++) {
		while (over[n + 1][0] < i) n++;
		const [[a, low], [b, high]] = [over[n], over[n + 1]];
		line[i].y = Math.max(line[i].y, low + ((high - low) * (i - a)) / (b - a));
	}
}

/** A kite in the air on its string. */
export class Flown {
	readonly group = new Group();
	readonly at = new Vector3();
	/** How much string its flyer would have out, and whether they tug at it. */
	string = STRING;
	tugs = false;
	private readonly sail: Mesh;
	private readonly strands: Mesh;
	private readonly line = Array.from({ length: STEPS + 1 }, () => new Vector3());
	private readonly tails: { foot: Vector3; of: Vector3[]; bows: { mesh: Mesh; at: number }[] }[];
	private readonly tow: Vector3;
	private readonly held = new Vector3();
	private readonly air = new Vector3();
	private long = 0;
	private tug = 0;
	/** How far round it goes from where the wind would have it, how steeply it has to go up there, and when it looks again. */
	private off = 0;
	private over = 0;
	private looks = 0;

	constructor(
		readonly ref: KiteRef,
		look: Material | Material[],
	) {
		const { bows, count, pieces, ribbon } = TRIMS[ref];
		const { feet, tow } = SEWN[ref];
		this.tow = metres(tow);
		this.sail = new Mesh(kite(ref), look);
		const shapes = bows.map(([cloth, knot]) => sewn(SEWN.bow, { cloth, knot }));
		this.tails = feet.map((foot) => ({
			foot: metres(foot),
			of: Array.from({ length: pieces + 1 }, () => new Vector3()),
			bows: Array.from({ length: count }, (_, i) => ({ mesh: new Mesh(shapes[i % shapes.length], look), at: Math.round(((i + 1) / count) * (pieces - 1)) })),
		}));
		const corners = (STEPS + feet.length * pieces) * 6;
		const shape = new BufferGeometry();
		for (const name of ['position', 'normal']) shape.setAttribute(name, new BufferAttribute(new Float32Array(corners * 3), 3).setUsage(DynamicDrawUsage));
		shape.setAttribute('uv', new BufferAttribute(new Float32Array(Array.from({ length: corners }, (_, i) => inked(i < STEPS * 6 ? 'linen' : ribbon, 0.5, 0.5)).flat()), 2));
		this.strands = new Mesh(shape, look);
		this.strands.frustumCulled = false;
		this.group.add(this.sail, this.strands, ...this.tails.flatMap((t) => t.bows.map((b) => b.mesh)));
	}

	/** Flies on: `hand` holds the string, `wind` is how fast the air goes over the land, and `top` is how high what stands at a place is. Taken `down`, it comes in along its string. Returns false once it is in. */
	update(dt: number, now: number, hand: Vector3, wind: { x: number; y: number }, floor: number, eye: Vector3, down = false, top: (x: number, z: number) => number = () => -Infinity): boolean {
		const { air, at, held, sail } = this;
		const { swings } = TRIMS[this.ref];
		const begins = !this.long;
		if (begins) {
			this.long = LEAST;
			held.copy(hand);
			air.set(wind.x, 0, wind.y);
		}
		const more = Math.max(-IN * dt, Math.min(OUT * dt, this.string - this.long));
		this.long += down ? -dt * IN : more;
		if (this.long < LEAST) return false;
		this.tug += ((this.tugs && !down ? 1 : 0) - this.tug) * (1 - Math.exp(-dt * 7));
		// Whoever runs into the wind has more of it, and one put elsewhere has not run.
		const ran = dt > 0 && held.distanceTo(hand) < 1 ? hand.clone().sub(held).divideScalar(dt).setY(0) : new Vector3();
		held.copy(hand);
		air.lerp(new Vector3(wind.x, 0, wind.y).sub(ran), 1 - Math.exp(-dt * 2));
		const pace = air.length() + this.tug * TUGS;
		const long = this.long * (1 - DRAWS * this.tug);
		const free = CLIMBS[0] + (CLIMBS[1] - CLIMBS[0]) * MathUtils.smoothstep(pace, AIR[0], AIR[1]) + swings * (0.05 * Math.sin(now * 0.9) + 0.03 * Math.sin(now * 2.1));
		const blown = Math.atan2(air.z, air.x) + swings * (0.13 * Math.sin(now * 0.53) + 0.05 * Math.sin(now * 1.37 + 1));
		if ((this.looks -= dt) <= 0) {
			this.looks = LOOKS;
			let least = Infinity;
			const last = this.off;
			const needs = ROUNDS.map((off) => clears(hand, blown + off, long, free, top));
			ROUNDS.forEach((off, i) => {
				// It sways, so what is close by on either side is in its way too.
				const up = Math.max(...needs.slice(Math.max(0, i - 1), i + 2));
				const cost = up - free + (up > STEEPEST ? BARRED : 0) + TURNS * Math.abs(off) + STAYS * Math.abs(off - last);
				if (cost < least) [least, this.off, this.over] = [cost, off, Math.min(up, STEEPEST)];
			});
		}
		const up = Math.max(free, this.over);
		const round = blown + this.off;
		const to = new Vector3(Math.cos(round) * Math.cos(up), Math.sin(up), Math.sin(round) * Math.cos(up)).multiplyScalar(long).add(hand);
		const was = at.clone();
		at.lerp(to, begins || at.distanceTo(hand) > this.long * 1.5 + 5 ? 1 : 1 - Math.exp(-dt * FOLLOWS * (1 + this.tug)));
		at.sub(hand).clampLength(0, this.long).add(hand);
		// It waits before a roof until it is high enough to go over.
		if (!begins && top(at.x, at.z) + CLEARS > at.y && top(was.x, was.z) + CLEARS <= at.y && Math.hypot(was.x - hand.x, was.z - hand.z) < this.long) [at.x, at.z] = [was.x, was.z];
		const roof = top(at.x, at.z) + CLEARS;
		if (at.y < roof) at.y = Math.min(roof, Math.max(at.y, was.y + LIFTS * dt));
		at.y = Math.max(at.y, floor + CLEARS);

		const z = hand.clone().sub(at).normalize();
		const x = UP.clone().cross(z).normalize();
		x.applyAxisAngle(z, swings * (0.16 * Math.sin(now * 1.3) + 0.06 * Math.sin(now * 3.7)));
		sail.quaternion.setFromRotationMatrix(new Matrix4().makeBasis(x, z.clone().cross(x), z));
		sail.position.copy(at);
		// The wind bends it back and lets it go again.
		sail.scale.set(1, 1, 0.7 + 0.5 * MathUtils.smoothstep(pace, AIR[0], AIR[1]) + 0.05 * Math.sin(now * 8.3) + 0.03 * Math.sin(now * 13.1));
		sail.updateMatrix();

		const end = this.tow.clone().applyMatrix4(sail.matrix);
		const sag = long * (SAGS - TAUT * MathUtils.smoothstep(pace, ...(AIR as [number, number])));
		this.line.forEach((p, i) => {
			const t = i / STEPS;
			p.copy(hand).lerp(end, t).y -= sag * 4 * t * (1 - t);
		});
		drape(this.line, top);
		const trails = air.clone().multiplyScalar(0.16).add(new Vector3(0, -0.75, 0)).normalize();
		const aside = new Vector3().crossVectors(trails, z).normalize();
		this.tails.forEach(({ foot, of, bows }, k) => {
			of.forEach((p, i) => {
				if (!i) return void p.copy(foot).applyMatrix4(sail.matrix);
				p.copy(of[i - 1]).addScaledVector(trails, PIECE).addScaledVector(aside, 0.08 * Math.sin(now * 4.6 - i * 0.6 + k * 1.7));
				p.y = Math.max(p.y, top(p.x, p.z) + LIES);
			});
			for (const { mesh, at: i } of bows) {
				const along = of[i - 1].clone().sub(of[i + 1]).normalize();
				const face = z.clone().addScaledVector(along, -z.dot(along)).normalize();
				mesh.quaternion.setFromRotationMatrix(new Matrix4().makeBasis(along.clone().cross(face), along, face));
				mesh.rotateY(0.5 * Math.sin(now * 3.1 + i));
				mesh.position.copy(of[i]);
			}
		});
		this.draw(eye);
		return true;
	}

	/** Lays the string and the tails as bands that face the eye. */
	private draw(eye: Vector3): void {
		const [where, normal] = [this.strands.geometry.getAttribute('position'), this.strands.geometry.getAttribute('normal')] as BufferAttribute[];
		let n = 0;
		const across = (of: Vector3[], i: number, wide: number) => {
			const to = eye.clone().sub(of[i]);
			const off = to.length();
			return of[Math.min(of.length - 1, i + 1)].clone().sub(of[Math.max(0, i - 1)]).cross(to).setLength(Math.max(wide, off * SEEN) / 2);
		};
		const band = (of: Vector3[], wide: (i: number) => number) => {
			const sides = of.map((_, i) => across(of, i, wide(i)));
			for (let i = 0; i + 1 < of.length; i++) {
				const [a, b, c, d] = [of[i].clone().sub(sides[i]), of[i].clone().add(sides[i]), of[i + 1].clone().add(sides[i + 1]), of[i + 1].clone().sub(sides[i + 1])];
				for (const p of [a, b, c, a, c, d]) {
					where.setXYZ(n, p.x, p.y, p.z);
					normal.setXYZ(n++, 0, 1, 0);
				}
			}
		};
		band(this.line, () => THIN);
		const { pieces, wide } = TRIMS[this.ref];
		for (const { of } of this.tails) band(of, (i) => wide * (1 - (0.65 * i) / pieces));
		where.needsUpdate = normal.needsUpdate = true;
	}

	dispose(): void {
		this.group.removeFromParent();
		this.group.traverse((o) => o instanceof Mesh && o.geometry.dispose());
	}
}
