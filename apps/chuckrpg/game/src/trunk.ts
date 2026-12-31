import { BufferAttribute, BufferGeometry, Vector3 } from 'three';
import { inked, type Ink } from './gear';
import { BACK, type Felling } from './felling';

/** The foot of a trunk, as rings of its shape one over the other, each as many corners as it has sides and one more, in the way it stands but about its own foot. */
export interface Foot {
	rings: { at: Vector3; normal: Vector3; lie: [number, number]; grain: [number, number, number] }[][];
	/** Its middle and how wide it is from there where it is cut, in metres. */
	middle: Vector3;
	r: number;
}

/** Into how many each side of a trunk is cut, how high the rows are by the cut and how far over and under it those go, in metres. */
const SPLITS = 3;
const ROW = 0.025;
export const FINE = 0.3;
/** What a notch leaves of the trunk before its middle, and what the cut behind it leaves to turn on, of its width from the middle. */
const HEART = 0.3;
const HINGE = 0.16;
/** How high the cut behind it is at the bark, in metres, and how far a stroke gone wide goes in and how large it is. */
const KERF = 0.036;
const NICK = { deep: 0.028, wide: 0.075 };
/** How deep the woodman's scored line is, round where the heart of the cut goes, and how high, in metres. */
const SCORE = { deep: 0.007, high: 0.011 };

/** How far out toward the notch a trunk `r` wide goes at `h` over the heart of the cut, and how far back from its middle, in metres. */
export function reaches(work: Pick<Felling, 'back' | 'high' | 'low' | 'wants' | 'lip'>, r: number, h: number): { ahead: number; behind: number } {
	const { back, high, low, wants } = work;
	const apart = back >= wants;
	const above = h >= 0;
	const [out, open] = [(above ? high : low) / wants, work.lip(above)];
	const deep = r * (1 - HEART) * out;
	const ahead = out && Math.abs(h) < open ? r - deep * (1 - Math.abs(h) / open) : Infinity;
	const cut = Math.abs(h - BACK) / (KERF / 2);
	const far = r * (1 + HEART - HINGE) * Math.min(1, back / wants);
	return { ahead, behind: back && !apart && cut < 1 ? r - far * (1 - cut) ** 0.5 : Infinity };
}

interface Corner {
	at: Vector3;
	normal: Vector3;
	lie: [number, number];
	grain: [number, number, number];
	/** How much of a corner of bare wood it is: a scored one is only half. */
	cut: number;
}

/** One part of a trunk's foot: its bark, and the bare wood where that is cut. */
export interface Cut {
	bark: BufferGeometry;
	wood: BufferGeometry;
}

const bark = (all: Corner[]): BufferGeometry => {
	const g = new BufferGeometry();
	const set = (name: string, size: number, of: (c: Corner) => readonly number[]) => g.setAttribute(name, new BufferAttribute(new Float32Array(all.flatMap(of)), size));
	set('position', 3, (c) => c.at.toArray());
	set('normal', 3, (c) => c.normal.toArray());
	set('uv', 2, (c) => c.lie);
	set('aGrain', 3, (c) => c.grain);
	return g;
};
const wood = (all: { at: Vector3; ink: Ink }[]): BufferGeometry => {
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(new Float32Array(all.flatMap(({ at }) => at.toArray())), 3));
	g.setAttribute('uv', new BufferAttribute(new Float32Array(all.flatMap(({ at, ink }) => inked(ink, Math.abs(at.x * 3.1 + at.y * 7.3) % 1, Math.abs(at.z * 3.7 + at.y * 5.1) % 1))), 2));
	g.computeVertexNormals();
	return g;
};

/** The foot of a trunk as it is cut, its notch toward `face`, `cut` metres over its foot: all below the cut behind it, and all above. Felled, both have an end of bare wood. */
export function carved({ rings, middle, r }: Foot, face: Vector3, cut: number, work: Felling): { low: Cut; high: Cut } {
	const sides = rings[0].length - 1;
	const around = sides * SPLITS;
	const ends = work.down;
	const last = rings.length - 1;
	const mix = (a: number, b: number, t: number) => a + (b - a) * t;
	/** A corner of the trunk as it grew: so far round, between two of its rings. */
	const between = (k: number, n: number, t: number): Corner => {
		const i = Math.min(sides - 1, Math.floor(k / SPLITS));
		const s = k / SPLITS - i;
		const [a, b, c, d] = [rings[n][i], rings[n][i + 1], rings[n + 1][i], rings[n + 1][i + 1]];
		const at = a.at.clone().lerp(b.at, s).lerp(c.at.clone().lerp(d.at, s), t);
		const normal = a.normal.clone().lerp(b.normal, s).lerp(c.normal.clone().lerp(d.normal, s), t).normalize();
		const lie = [0, 1].map((e) => mix(mix(a.lie[e], b.lie[e], s), mix(c.lie[e], d.lie[e], s), t)) as [number, number];
		const grain = [0, 1, 2].map((e) => mix(mix(a.grain[e], b.grain[e], s), mix(c.grain[e], d.grain[e], s), t)) as [number, number, number];
		return { at, normal, lie, grain, cut: 0 };
	};
	/** The same at a height. */
	const level = (k: number, y: number): Corner => {
		const high = (n: number) => (n === last ? between(k, n - 1, 1) : between(k, n, 0)).at.y;
		let n = 0;
		while (n < last - 1 && y > high(n + 1)) n++;
		return between(k, n, Math.min(1, Math.max(0, (y - high(n)) / (high(n + 1) - high(n)))));
	};
	const aside = new Vector3(-face.z, 0, face.x);
	/** What the axe has left of it there. */
	const hewn = (c: Corner): Corner => {
		const { at } = c;
		const off = at.clone().sub(middle).setY(0);
		const h = at.y - cut;
		const [out, across] = [off.dot(face), off.dot(aside)];
		const { ahead, behind } = reaches(work, r, h);
		let [much, bare] = [0, 1];
		if (out > ahead) at.addScaledVector(face, -(much = out - ahead));
		else if (-out > behind) at.addScaledVector(face, (much = -out - behind));
		else {
			if (!ends && Math.abs(h) <= SCORE.high / 2 + 1e-6) [much, bare] = [SCORE.deep, 0.5];
			const round = Math.atan2(across, out);
			for (const [a, v] of work.scars) {
				const far = Math.hypot(Math.atan2(Math.sin(round - a), Math.cos(round - a)) * r, (h - v) * 2.2);
				if (far < NICK.wide) [much, bare] = [Math.max(much, NICK.deep * (1 - far / NICK.wide) ** 0.5), 1];
			}
			at.addScaledVector(off.normalize(), -much);
		}
		c.cut = much > 0.004 ? bare : 0;
		return c;
	};
	const rows: Corner[][] = [Array.from({ length: around + 1 }, (_, k) => between(k, 0, 0))];
	const foot = Math.max(...rings[0].map(({ at }) => at.y));
	const heights = [
		...[0.3, 0.6, 0.85].map((t) => mix(foot, cut - FINE, t)),
		...Array.from({ length: Math.round((FINE * 2) / ROW) + 1 }, (_, i) => cut - FINE + i * ROW),
		// It comes apart along the cut behind it.
		cut + BACK - 0.001,
		cut + BACK + 0.001,
		cut - SCORE.high / 2,
		cut + SCORE.high / 2,
	].sort((a, b) => a - b);
	for (const y of heights) rows.push(Array.from({ length: around + 1 }, (_, k) => hewn(level(k, y))));
	for (let n = 1; n <= last; n++) if (n === last || Math.min(...rings[n].map(({ at }) => at.y)) > cut + FINE + 0.05) rows.push(Array.from({ length: around + 1 }, (_, k) => (n === last ? between(k, n - 1, 1) : between(k, n, 0))));
	const parts = rows.findIndex((_, i) => i > 0 && heights[i - 1] > cut + BACK);
	const make = (from: number, to: number): Cut => {
		const skin: Corner[] = [];
		const bare: { at: Vector3; ink: Ink }[] = [];
		for (let j = from; j < to; j++)
			for (let k = 0; k < around; k++) {
				const four = [rows[j][k], rows[j][k + 1], rows[j + 1][k], rows[j + 1][k + 1]];
				const six = [0, 1, 2, 1, 3, 2].map((i) => four[i]);
				if (four.reduce((sum, c) => sum + c.cut, 0) < 2) skin.push(...six);
				else {
					// The heartwood is darker than what lies under the bark.
					const heart = Math.hypot(four[0].at.x - middle.x, four[0].at.z - middle.z) < r * 0.55;
					bare.push(...six.map(({ at }) => ({ at, ink: (heart ? 'crust' : 'crumb') as Ink })));
				}
			}
		if (ends) {
			const under = from === 0;
			const rim = rows[under ? to : from];
			const heart = rim.slice(0, -1).reduce((sum, c) => sum.add(c.at), new Vector3()).divideScalar(around);
			const within = (c: Corner, t: number) => heart.clone().lerp(c.at, t);
			for (let k = 0; k < around; k++) {
				const [a, b] = under ? [rim[k + 1], rim[k]] : [rim[k], rim[k + 1]];
				bare.push(...[heart, within(b, 0.55), within(a, 0.55)].map((at) => ({ at: at.clone(), ink: 'crust' as Ink })));
				for (const at of [within(a, 0.55), within(b, 0.55), a.at, b.at, a.at, within(b, 0.55)]) bare.push({ at: at.clone(), ink: 'crumb' });
			}
			// What tore as it went: splinters along the strip it turned on.
			const at = middle.clone().addScaledVector(face, r * (HEART - HINGE / 2)).setY(cut + BACK);
			for (let i = 0; i < 7; i++) {
				const own = ((i * 61 + 17) % 23) / 23;
				const p = at.clone().addScaledVector(aside, (i / 6 - 0.5 + (own - 0.5) * 0.12) * r * 1.4).addScaledVector(face, (own - 0.5) * r * 0.16);
				const high = (under ? 1 : -1) * (0.012 + own * own * 0.075);
				const [w, d] = [aside.clone().multiplyScalar(r * (0.05 + own * 0.1)), face.clone().multiplyScalar(0.022)];
				const tip = p.clone().addScaledVector(aside, (own - 0.5) * 0.05).setY(p.y + high);
				const base = [p.clone().sub(w), p.clone().add(d), p.clone().add(w), p.clone().sub(d)];
				base.forEach((b, n) => {
					const next = base[(n + 1) % 4];
					bare.push(...(under ? [b, next, tip] : [next, b, tip]).map((q) => ({ at: q.clone(), ink: 'crumb' as Ink })));
				});
			}
		}
		return { bark: bark(skin), wood: wood(bare) };
	};
	return { low: make(0, parts - 1), high: make(ends ? parts : parts - 1, rows.length - 1) };
}
