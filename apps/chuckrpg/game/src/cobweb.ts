import { BufferAttribute, BufferGeometry, CanvasTexture, Ray, Vector3 } from 'three';
import { DEEP, OPEN } from './doorway';
import { chance } from './masonry';
import type { Ref } from './pack';
import { BARROWS, base, type Barrow } from './valley';

export const SILK: Ref = 'spider-silk';

/** One web strung in a corner: where the corner is, the ways down the jamb and in along the lintel, how far it reaches along each, and which way is out of the doorway. */
export interface Web {
	corner: Vector3;
	down: Vector3;
	along: Vector3;
	out: Vector3;
	/** How far down and along it is anchored, in metres. */
	high: number;
	wide: number;
	/** How far its free edge bellies out of the doorway, in metres, and which of the pictures it is. */
	bow: number;
	look: number;
	/** How much silk it gives. */
	silk: number;
}

/** How many pictures the sheet holds, side by side, and how many texels each is. */
export const LOOKS = 4;
const TEXELS = 128;
/** How far its free edge is drawn in toward the corner, of its length. */
const SAG = 0.22;
/** How many steps round from the jamb to the lintel, and out from the corner, it is made of. */
const ROUND = 6;
const OUT = 4;

/** The cobwebs in a barrow's doorway, before its door: most corners have one, some two, of their own sizes. */
export function strung(b: Barrow, salt: number): Web[] {
	const out = new Vector3(b.dx, 0, b.dz);
	const webs: Web[] = [];
	for (const [k, s] of [-1, 1].entries()) {
		for (let layer = 0; layer < 2; layer++) {
			const roll = (n: number) => chance(k * 2 + layer, salt, 700 + n);
			if (roll(0) > (layer ? 0.3 : 0.9)) continue;
			const depth = DEEP - 0.05 - layer * 0.05;
			const corner = new Vector3(b.x + b.dx * depth + b.dz * s * (OPEN.w / 2), base(b) + OPEN.h, b.z + b.dz * depth - b.dx * s * (OPEN.w / 2));
			const big = layer ? 0.55 : 1;
			const [high, wide] = [(0.2 + roll(1) * 0.3) * big, (0.18 + roll(2) * 0.26) * big];
			webs.push({
				corner,
				down: new Vector3(0, -1, 0),
				along: new Vector3(-b.dz * s, 0, b.dx * s),
				out,
				high,
				wide,
				bow: (0.02 + roll(3) * 0.05) * (roll(4) < 0.5 ? 1 : -0.6),
				look: Math.floor(roll(5) * LOOKS),
				silk: high * wide > 0.08 ? 2 : 1,
			});
		}
	}
	return webs;
}

/** Every barrow's cobwebs, in the order the barrows are. */
export const WEBS: Web[] = BARROWS.flatMap((b, i) => strung(b, i * 7 + 3));

/** How far out from the corner the free edge is, round from the jamb (0) to the lintel (π/2), in the picture's own measure. */
const edge = (a: number) => (1 / (Math.cos(a) + Math.sin(a))) * (1 - SAG * Math.sin(2 * a));

/** A point on the web, `a` round from the jamb and `r` of the way out to its edge, with `sway` metres more belly. */
export function on(w: Web, a: number, r: number, sway = 0, to = new Vector3()): Vector3 {
	const e = edge(a) * r;
	const belly = (w.bow + sway) * r * Math.sin(2 * a);
	return to
		.copy(w.corner)
		.addScaledVector(w.down, Math.cos(a) * e * w.high)
		.addScaledVector(w.along, Math.sin(a) * e * w.wide)
		.addScaledVector(w.out, belly)
		.addScaledVector(w.down, Math.abs(belly) * 0.4);
}

/** Its middle, and the low hem of it by the jamb, where a hand takes hold of it. */
export const middle = (w: Web, to = new Vector3()) => on(w, Math.PI / 4, 0.55, 0, to);
export const hem = (w: Web, to = new Vector3()) => on(w, 0.35, 0.9, 0, to);

/** A web as faces, a little bellied rather than flat: a fan from the corner out to its sagging edge. `grown` is how far it is spun, 0 to 1. */
export function spin(w: Web, grown = 1, sway = 0): BufferGeometry {
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(new Float32Array((ROUND + 1) * (OUT + 1) * 3), 3));
	const uv: number[] = [];
	const index: number[] = [];
	for (let i = 0; i <= ROUND; i++) {
		const a = (i / ROUND) * (Math.PI / 2);
		for (let j = 0; j <= OUT; j++) {
			const e = edge(a) * (j / OUT);
			uv.push((w.look + Math.sin(a) * e * 0.98) / LOOKS, 1 - Math.cos(a) * e * 0.98);
			if (i < ROUND && j < OUT) {
				const [p, q] = [i * (OUT + 1) + j, (i + 1) * (OUT + 1) + j];
				index.push(p, q, p + 1, q, q + 1, p + 1);
			}
		}
	}
	g.setAttribute('uv', new BufferAttribute(new Float32Array(uv), 2));
	g.setIndex(index);
	shape(g, w, grown, sway);
	return g;
}

/** Puts a web's points where they are, spun `grown` of the way and swaying `sway` metres; a hand that has hold of it at `pull.to` draws it out `pull.much` of the way there, most where it is held and none at the stone. */
export function shape(g: BufferGeometry, w: Web, grown: number, sway: number, pull?: { to: Vector3; much: number }): void {
	const at = g.getAttribute('position') as BufferAttribute;
	const p = new Vector3();
	for (let i = 0; i <= ROUND; i++)
		for (let j = 0; j <= OUT; j++) {
			const a = (i / ROUND) * (Math.PI / 2);
			on(w, a, (j / OUT) * grown, sway * (j / OUT), p);
			if (pull) p.lerp(pull.to, pull.much * (j / OUT) * Math.sin(2 * a) ** 0.5);
			at.setXYZ(i * (OUT + 1) + j, p.x, p.y, p.z);
		}
	at.needsUpdate = true;
	g.computeVertexNormals();
	g.computeBoundingSphere();
}

/** The web in the middle of the view within `reach` metres, if any. */
export function aimed(eye: Vector3, look: Vector3, webs: readonly Web[], reach: number, up: (i: number) => boolean = () => true): number | null {
	const ray = new Ray(eye, look);
	const [a, b, c, hit] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	let [best, least] = [null as number | null, reach];
	webs.forEach((w, i) => {
		if (!up(i)) return;
		a.copy(w.corner);
		on(w, 0, 1, 0, b);
		on(w, Math.PI / 2, 1, 0, c);
		// The face it spans, grown a little, for a thing so thin.
		const m = a.clone().add(b).add(c).divideScalar(3);
		for (const p of [a, b, c]) p.lerp(m, -0.15);
		const at = ray.intersectTriangle(a, b, c, false, hit);
		const far = at ? at.distanceTo(eye) : Infinity;
		if (far < least) [best, least] = [i, far];
	});
	return best;
}

/** A small seeded roll, so the pictures are the same each time. */
function rolls(seed: number): () => number {
	let s = seed * 9301 + 49297;
	return () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646;
}

/** The pictures of the webs side by side: a frame thread along the sagging edge, radii out from a hub near the corner, the spiral sagging between them and broken in places, a tangle in the corner, and dust caught on it. */
export function woven(): CanvasTexture {
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [TEXELS * LOOKS, TEXELS];
	const g = canvas.getContext('2d')!;
	g.lineCap = 'round';
	for (let k = 0; k < LOOKS; k++) {
		const roll = rolls(k + 1);
		g.save();
		g.translate(k * TEXELS, 0);
		g.beginPath();
		g.rect(0, 0, TEXELS, TEXELS);
		g.clip();
		const S = TEXELS * 0.98;
		// Picture x runs in along the lintel, y down the jamb.
		const at = (a: number, r: number): [number, number] => [Math.sin(a) * edge(a) * r * S, Math.cos(a) * edge(a) * r * S];
		const thread = (shade: number, width = 1) => {
			g.strokeStyle = `rgba(${shade}, ${shade - 4}, ${shade - 12}, 1)`;
			g.lineWidth = width;
		};
		thread(225, 1.3);
		g.beginPath();
		for (let i = 0; i <= 24; i++) (i ? g.lineTo : g.moveTo).call(g, ...at((i / 24) * (Math.PI / 2), 0.985));
		g.stroke();
		const hub = 0.12 + roll() * 0.14;
		const hubAt = at(Math.PI / 4 + (roll() - 0.5) * 0.3, hub);
		const spokes = 6 + Math.floor(roll() * 4);
		const angles = Array.from({ length: spokes }, (_, i) => Math.min(Math.PI / 2, Math.max(0, ((i + 0.5 + (roll() - 0.5) * 0.6) / spokes) * (Math.PI / 2))));
		angles.unshift(0.02);
		angles.push(Math.PI / 2 - 0.02);
		const ends = angles.map((a) => at(a, 0.985));
		thread(215, 1);
		for (const [x, y] of ends) {
			g.beginPath();
			g.moveTo(...hubAt);
			g.quadraticCurveTo((hubAt[0] + x) / 2 + (roll() - 0.5) * 6, (hubAt[1] + y) / 2 + (roll() - 0.5) * 6, x, y);
			g.stroke();
		}
		// The spiral: each turn sags toward the hub between two radii, and a few spans are torn.
		for (let t = 0.12 + roll() * 0.05; t < 0.95; t += 0.06 + t * 0.07 + roll() * 0.03) {
			thread(200 + Math.floor(roll() * 40), roll() < 0.2 ? 1.4 : 0.9);
			for (let i = 0; i + 1 < ends.length; i++) {
				if (roll() < 0.12 + t * 0.1) continue;
				const point = (e: [number, number]): [number, number] => [hubAt[0] + (e[0] - hubAt[0]) * t, hubAt[1] + (e[1] - hubAt[1]) * t];
				const [p, q] = [point(ends[i]), point(ends[i + 1])];
				const sag = 0.82 + roll() * 0.08;
				g.beginPath();
				g.moveTo(...p);
				g.quadraticCurveTo(hubAt[0] + ((p[0] + q[0]) / 2 - hubAt[0]) * sag, hubAt[1] + ((p[1] + q[1]) / 2 - hubAt[1]) * sag, ...q);
				g.stroke();
			}
		}
		// Old silk thickened into a sheet in the very corner.
		thread(185, 0.8);
		for (let i = 0; i < 26; i++) {
			const [a, b] = [at(roll() * (Math.PI / 2), roll() * hub * 1.6), at(roll() * (Math.PI / 2), roll() * hub * 1.9)];
			g.beginPath();
			g.moveTo(...a);
			g.lineTo(...b);
			g.stroke();
		}
		// Grit and a husk or two caught in it.
		g.fillStyle = 'rgba(150, 140, 120, 1)';
		for (let i = 0; i < 10; i++) {
			const [x, y] = at(roll() * (Math.PI / 2), 0.15 + roll() * 0.75);
			g.fillRect(x, y, 1 + roll() * 1.5, 1 + roll() * 1.5);
		}
		if (roll() < 0.7) {
			const [x, y] = at(0.4 + roll() * 0.8, 0.4 + roll() * 0.35);
			g.fillStyle = 'rgba(205, 200, 185, 1)';
			g.beginPath();
			g.ellipse(x, y, 2.2, 3.2, roll() * 3, 0, Math.PI * 2);
			g.fill();
		}
		g.restore();
	}
	return new CanvasTexture(canvas);
}
