import { BoxGeometry, BufferGeometry, ConeGeometry, CylinderGeometry, Float32BufferAttribute, IcosahedronGeometry, Quaternion, Vector3 } from 'three';
import { inked, type Ink } from './gear';
import { chance } from './masonry';
import { axes, type Rock } from './outcrop';
import { HOLD, LOOKS, type Form, type Working } from './vein';

type At = [u: number, h: number];

/** The corners of a nugget's faces, three to each, all a metre from its middle. */
const FACETS = (() => {
	const corners = (g: BufferGeometry) => {
		const p = (g.index ? g.toNonIndexed() : g).getAttribute('position');
		return Array.from({ length: p.count }, (_, i) => new Vector3().fromBufferAttribute(p, i));
	};
	// A crystal stands along y, six-sided, its foot in the rock.
	const point = [...corners(new CylinderGeometry(0.42, 0.5, 1.3, 6, 1, true).translate(0, 0.15, 0)), ...corners(new ConeGeometry(0.42, 0.6, 6, 1, true).translate(0, 1.1, 0))];
	return { lump: corners(new IcosahedronGeometry(1, 0)), block: corners(new BoxGeometry(1.5, 1.05, 1.25)), point } satisfies Record<Form, Vector3[]>;
})();
/** How unevenly the corners of each are drawn out. */
const UNEVEN: Record<Form, number> = { lump: 0.5, block: 0.28, point: 0.12 };

const UP = new Vector3(0, 1, 0);
const LEANS = new Vector3();

/** Where on its colour each corner of a grained face is. */
const GRAIN = [[0.5, 0.1], [0.1, 0.9], [0.9, 0.9]] as const;

/** Gathers flat shapes of one colour each. */
class Sheet {
	private readonly position: number[] = [];
	private readonly normal: number[] = [];
	private readonly uv: number[] = [];
	private readonly n = new Vector3();
	private readonly e = new Vector3();

	/** All of one shade, or with the grain of its colour if `shade` is left out. */
	triangle(a: Vector3, b: Vector3, c: Vector3, ink: Ink, shade?: number): void {
		this.n.subVectors(b, a).cross(this.e.subVectors(c, a)).normalize();
		[a, b, c].forEach((p, k) => {
			const [u, w] = inked(ink, shade ?? GRAIN[k][0], shade === undefined ? GRAIN[k][1] : 0.5);
			this.position.push(p.x, p.y, p.z);
			this.normal.push(this.n.x, this.n.y, this.n.z);
			this.uv.push(u, w);
		});
	}

	/** A piece of ore about `at`, no two of one shape; `roll` is by its salt. A crystal grows the way `out`. */
	nugget(at: Vector3, size: number, ink: Ink, bright: Ink, roll: (k: number) => number, form: Form = 'lump', out?: Vector3): void {
		const turned = new Quaternion();
		if (form === 'point' && out) turned.setFromUnitVectors(UP, LEANS.set(roll(0) - 0.5, roll(1) - 0.5, roll(3) - 0.5).multiplyScalar(1.5).add(out).normalize());
		else turned.setFromAxisAngle(LEANS.set(roll(0) - 0.5, roll(1) - 0.5, roll(3) - 0.5).normalize(), roll(4) * (form === 'block' ? 0.9 : 6.3));
		const corners = FACETS[form].map((f) => {
			// The same corner of each face it is in goes to the same place.
			const far = size * (1 - UNEVEN[form] / 2 + UNEVEN[form] * chance(Math.round(f.x * 9 + f.z * 31), Math.round(f.y * 9), Math.round(roll(2) * 999)));
			return f.clone().applyQuaternion(turned).multiplyScalar(far).add(at);
		});
		// Two triangles to each flat side of a block or a crystal, of one shade.
		const flat = (k: number) => (form === 'lump' ? k : Math.floor(k / 6) * 6);
		for (let k = 0; k < corners.length; k += 3) this.triangle(corners[k], corners[k + 1], corners[k + 2], roll(10 + flat(k)) < (form === 'point' ? 0.4 : 0.22) ? bright : ink, roll(60 + flat(k)));
	}

	build(): BufferGeometry {
		return new BufferGeometry()
			.setAttribute('position', new Float32BufferAttribute(this.position, 3))
			.setAttribute('normal', new Float32BufferAttribute(this.normal, 3))
			.setAttribute('uv', new Float32BufferAttribute(this.uv, 2));
	}
}

/** A lump of ore by itself, about its own middle. */
export function nugget(size: number, ink: Ink, bright: Ink, salt: number, form: Form = 'lump'): BufferGeometry {
	const sheet = new Sheet();
	sheet.nugget(new Vector3(), size, ink, bright, (k) => chance(salt, k, 700), form);
	return sheet.build();
}

/** The cracks in a rock as it is worked, what the blows have broken pale, and the ore still in it. `grown` is how far the last blow's cracks have run, 0 to 1. */
export function cracks(rock: Rock, work: Working, grown = 1): BufferGeometry {
	const { v } = rock;
	const { ink, bright, form } = LOOKS[v.ore];
	const { out } = axes(v);
	const { path, forks } = work.seam;
	const sheet = new Sheet();
	const roll = (k: number) => chance(v.salt, k, 500);
	const on = (u: number, h: number, off: number) => rock.on(u, h, off);
	/** An uneven patch, `sides` to it. */
	const patch = ([u, h]: At, r: number, of: Ink, off: number, salt: number, sides = 7) => {
		const rim = Array.from({ length: sides }, (_, k) => {
			const [way, far] = [(k / sides) * Math.PI * 2 + roll(salt) * 6, r * (0.6 + 0.6 * roll(salt + k + 1))];
			return on(u + Math.cos(way) * far, h + Math.sin(way) * far, off);
		});
		const middle = on(u, h, off);
		rim.forEach((p, k) => sheet.triangle(middle, p, rim[(k + 1) % sides], of, sides > 4 ? undefined : roll(salt + 20)));
	};
	/** A bit of ore standing a little out of the rock, three to five sides to it. */
	const pip = ([u, h]: At, r: number, of: Ink, salt: number) => {
		const sides = 3 + Math.floor(roll(salt) * 3);
		const rim = Array.from({ length: sides }, (_, k) => {
			const [way, far] = [((k + 0.7 * roll(salt + k + 1)) / sides) * Math.PI * 2, r * (0.6 + 0.7 * roll(salt + k + 7))];
			return on(u + Math.cos(way) * far * 1.3, h + Math.sin(way) * far, 0.001);
		});
		const peak = on(u + (roll(salt + 13) - 0.5) * r, h + (roll(salt + 14) - 0.5) * r, r * 0.55);
		rim.forEach((p, k) => sheet.triangle(peak, p, rim[(k + 1) % sides], of, roll(salt + 20 + k)));
	};
	/** The ore itself between two places, a band that swells and thins, in flat facets. */
	const band = (a: At, b: At, wide: number, salt: number) => {
		const [du, dh] = [b[0] - a[0], b[1] - a[1]];
		const long = Math.hypot(du, dh) || 1;
		const many = Math.max(2, Math.ceil(long / 0.022));
		const at = (n: number) => {
			const t = n / many;
			// Wider toward its ends, where the ore gathers.
			const half = wide * (0.35 + 0.65 * Math.abs(2 * t - 1)) * (0.45 + 0.9 * roll(salt + n));
			const mid = (roll(salt + n + 40) - 0.5) * 0.012;
			const put = (o: number, off: number) => on(a[0] + du * t - (dh / long) * o, a[1] + dh * t + (du / long) * o, off);
			return [put(mid - half, 0.001), put(mid, 0.003 + 0.003 * roll(salt + n + 80)), put(mid + half * (0.6 + 0.8 * roll(salt + n + 120)), 0.001)];
		};
		for (let n = 0; n < many; n++) {
			const [p, q] = [at(n), at(n + 1)];
			for (const k of [0, 1]) {
				const of = roll(salt + n * 2 + k + 160) < 0.16 ? bright : ink;
				sheet.triangle(p[k], q[k], q[k + 1], of, roll(salt + n * 4 + k + 200));
				sheet.triangle(p[k], q[k + 1], p[k + 1], of, roll(salt + n * 4 + k + 202));
			}
		}
	};
	/** Rock broken off, `r` across: chips in two rings, each of its own shade, ragged at the rim. */
	const broken = ([u, h]: At, r: number, of: Ink, off: number, salt: number, sides = 9) => {
		const ring = (much: number, k0: number) =>
			Array.from({ length: sides }, (_, k) => {
				const [way, far] = [((k + 0.6 * (roll(salt + k0 + k) - 0.5)) / sides) * Math.PI * 2, r * much * (0.7 + 0.6 * roll(salt + k0 + k + 100))];
				return on(u + Math.cos(way) * far, h + Math.sin(way) * far, off);
			});
		const [middle, near, rim] = [on(u, h, off), ring(0.5, 0), ring(1, 200)];
		for (let k = 0; k < sides; k++) {
			const l = (k + 1) % sides;
			sheet.triangle(middle, near[k], near[l], of, roll(salt + 300 + k));
			sheet.triangle(near[k], rim[k], rim[l], of, roll(salt + 320 + k));
			sheet.triangle(near[k], rim[l], near[l], of, roll(salt + 340 + k));
		}
	};
	/** A crack from `a` toward `b`, wandering off its line between them, as far along as `upto`, with the lower lip of it broken pale if it is `open`. */
	const crack = (a: At, b: At, wide: number, salt: number, { taper = 1, upto = 1, open = false } = {}) => {
		const [du, dh] = [b[0] - a[0], b[1] - a[1]];
		const long = Math.hypot(du, dh) || 1;
		const [nu, nh] = [-dh / long, du / long];
		const many = Math.max(2, Math.ceil(long / 0.03));
		const last = Math.min(many, many * upto);
		const place = (n: number): At => {
			const t = n / many;
			const wander = n <= 0 || n >= many ? 0 : (roll(salt * 50 + Math.round(n)) - 0.5) * 0.03;
			return [a[0] + du * t + nu * wander, a[1] + dh * t + nh * wander];
		};
		for (let n = 0; n < last; n++) {
			const [p, q] = [place(n), place(Math.min(last, n + 1))];
			const thick = (k: number) => (wide / 2) * (1 - (1 - taper) * (k / many)) * (upto < 1 ? Math.max(0.15, 1 - k / last) : 1) * (0.75 + 0.5 * roll(salt * 50 + k + 25));
			const [w0, w1] = [thick(n), thick(n + 1)];
			const strip = (of: Ink, off: number, lo: number, hi: number) => {
				const c = [on(p[0] + nu * lo * w0, p[1] + nh * lo * w0, off), on(q[0] + nu * lo * w1, q[1] + nh * lo * w1, off), on(q[0] + nu * hi * w1, q[1] + nh * hi * w1, off), on(p[0] + nu * hi * w0, p[1] + nh * hi * w0, off)];
				sheet.triangle(c[0], c[1], c[2], of, roll(salt + n));
				sheet.triangle(c[0], c[2], c[3], of, roll(salt + n));
			};
			if (open) strip('chalk', 0.004, nh >= 0 ? -2 : -1, nh >= 0 ? 1 : 2);
			strip('dark', 0.007, -1, 1);
		}
	};
	/** What one blow cracks about it: `rays` of them, each forking once. */
	const web = ([u, h]: At, rays: number, long: number, salt: number, upto: number) => {
		for (let k = 0; k < rays; k++) {
			const way = ((k + 0.7 * roll(salt + k)) / rays) * Math.PI * 2 + roll(salt + 30) * 6;
			const far = long * (0.55 + 0.6 * roll(salt + k + 10));
			const mid: At = [u + Math.cos(way) * far * 0.6, h + Math.sin(way) * far * 0.6];
			const bend = way + (roll(salt + k + 20) - 0.5) * 1.1;
			crack([u, h], mid, 0.011, salt + k, { taper: 0.6, upto: Math.min(1, upto * 1.6) });
			if (upto <= 0.6) continue;
			const rest = (upto - 0.6) / 0.4;
			crack(mid, [mid[0] + Math.cos(bend) * far * 0.45, mid[1] + Math.sin(bend) * far * 0.45], 0.007, salt + k + 7, { taper: 0.1, upto: rest });
			if (roll(salt + k + 40) < 0.6) crack(mid, [mid[0] + Math.cos(bend + 0.9) * far * 0.3, mid[1] + Math.sin(bend + 0.9) * far * 0.3], 0.006, salt + k + 14, { taper: 0.1, upto: rest });
		}
	};
	const [u0, h0] = path[0];
	const lead: At = path[1] ? [u0 - (path[1][0] - u0) * 0.45, h0 - (path[1][1] - h0) * 0.3] : [u0, h0];
	const from = (k: number): At => (k ? path[k - 1] : lead);
	const into = work.bit / work.deep;
	const fresh = work.bit ? null : work.last;
	// The seam: ore in flecks along it, closer about each place that holds some, and the crack, which has run as far as the next.
	path.forEach((to, k) => {
		const a = from(k);
		if (k >= work.done) band(a, to, 0.028, 4000 + k * 400);
		const many = Math.ceil(Math.hypot(to[0] - a[0], to[1] - a[1]) / 0.012);
		for (let n = 0; n < many; n++) {
			const s = k * 90 + n * 3;
			const t = (n + roll(s)) / many;
			const near = Math.min(1, Math.abs(1 - t) * 3 + 0.35);
			const spot: At = [a[0] + (to[0] - a[0]) * t, a[1] + (to[1] - a[1]) * t + (roll(s + 1) + roll(s + 5) + roll(s + 6) - 1.5) * 0.085 * near];
			pip(spot, 0.005 + 0.013 * roll(s + 2) ** 2, roll(s + 3) < 0.25 ? bright : ink, s + 7);
		}
		if (k < work.done) crack(a, to, 0.026, k + 1, { open: true });
		else if (k === work.done) crack(a, to, 0.012 + 0.012 * into, k + 1, { open: true, upto: fresh === 'frees' ? 0.3 + 0.7 * grown : 1 });
		else crack(a, to, 0.005, k + 1);
	});
	// Past both its ends the ore goes on to the sides of the rock, too thin there to be worked.
	const [first, final] = [path[0], path[path.length - 1]];
	for (const [n, end] of [first, final].entries()) {
		const side = Math.sign(end[0]) || 1;
		let a = end;
		for (let k = 0; Math.abs(a[0]) < v.w / 2 - 0.12 && k < 8; k++) {
			const b: At = [a[0] + side * 0.17, Math.max(0.15, Math.min(v.high * 0.85, a[1] + (roll(5000 + n * 20 + k) - 0.45) * 0.14))];
			band(a, b, 0.024 * (1 - k * 0.09), 7000 + n * 4000 + k * 400);
			a = b;
		}
	}
	const latest = (is: boolean) => (is ? grown : 1);
	path.forEach((at, k) => {
		const freed = k < work.done;
		const bits = freed ? work.deep : k === work.done ? work.bit : 0;
		const now = freed ? k === work.done - 1 && fresh === 'frees' : k === work.done && work.last === 'bites';
		if (bits) broken(at, freed ? 0.105 : 0.05 + 0.045 * into, 'chalk', 0.003, 800 + k * 40);
		for (let b = 0; b < bits; b++) web(at, 4 + b, 0.07 + 0.035 * b, 900 + k * 200 + b * 60, latest(now && b === bits - 1));
		if (freed) return void patch(at, 0.052, 'dark', 0.004, 850 + k * 40, 8);
		// The ore stands out further the more of the rock about it is gone.
		for (let n = 0; n < 8; n++) {
			const s = 2000 + k * 100 + n * 11;
			const [way, far] = [n * 0.9 + roll(s) * 0.8, n ? 0.04 + 0.04 * roll(s + 1) : 0];
			const size = n ? 0.015 + 0.015 * roll(s + 2) : 0.04;
			sheet.nugget(on(at[0] + Math.cos(way) * far, at[1] + Math.sin(way) * far * 0.8, size * (0.15 + 0.6 * into)), size, ink, bright, (q) => chance(s, q, v.salt), form, out);
		}
	});
	// Where a blow glanced off, the rock is chipped pale, and cracked further the nearer it is to falling apart.
	work.scars.forEach((at, k) => {
		broken(at, 0.04, 'chalk', 0.004, 1500 + k * 30, 6);
		web(at, 3 + k, 0.09 + 0.05 * (HOLD - work.hold), 1600 + k * 60, latest(k === work.scars.length - 1 && work.last === 'glances'));
	});
	forks.forEach(({ from: k, to }, n) => {
		crack(path[k], to, 0.01, 20 + n, { taper: 0.3 });
		for (let m = 0; m < 3; m++) {
			const s = 3000 + n * 50 + m * 11;
			const size = 0.011 + 0.01 * roll(s);
			sheet.nugget(on(to[0] + (roll(s + 1) - 0.5) * 0.05, to[1] + (roll(s + 2) - 0.5) * 0.05, size * 0.2), size, 'gold', 'crust', (q) => chance(s, q, v.salt));
		}
	});
	return sheet.build();
}
