import { Vector3 } from 'three';
import { CELL, type Spot } from './dungeon';
import { GIRTH } from './foe';
import { girth, type Prop } from './props';
import { whole, type Search } from './search';
import { CLIMBS, type Warren } from './warren';

/** Six steps to a cell, so there is a way between what stands about. */
const PER = 6;
const STEP = CELL / PER;
/** How far round the player ways are known, in steps, and how long they are trusted, in seconds. */
const FAR = 33;
const WIDE = FAR * 2 + 1;
const ALL = WIDE * WIDE;
const TRUST = 0.25;
/** How near a wall a body's middle may go, and how near someone standing it is worth going round. */
const CLEAR = GIRTH - 0.03;
const ABOUT = 0.55;
const SHUT = 255;
/** A shut door: a wall to all but those who open doors, what each step through it costs them, and how near they come before they do, in metres. */
const DOOR = 254;
const LATCH = 30;
/** Where only those who go from level to level walk. */
const BEND = 253;
const AT_HAND = 1.15;
/** What a step costs straight and aslant, and how much more beside someone. */
const [ALONG, ASLANT, BESIDE] = [10, 14, 25];
/** The four ways straight on, how much a place off to the side is still worth of one straight ahead, and how much less one by a wall, in metres. */
const AROUND = [[1, 0], [-1, 0], [0, 1], [0, -1]];
const ONWARD = 0.25;
const HUGS = 0.25;
/** How much further on than someone a place has to be for it to be worth going ahead to, in metres. */
const WORTH = 1.5;
const ROUND = [[1, 0, ALONG], [-1, 0, ALONG], [0, 1, ALONG], [0, -1, ALONG], [1, 1, ASLANT], [1, -1, ASLANT], [-1, 1, ASLANT], [-1, -1, ASLANT]];
/** How far from where it is asked for a way may begin and end, in steps. */
const OFF = 4;
/** How long a way is followed before it is looked for again, in seconds, and how far what it leads to may go meanwhile. */
const KEEPS = 0.4;
const MOVED = 0.5;
/** How near a place is gone straight to past whoever stands by it, in metres. */
const NIGH = 1;
/** How many places are laid out, how many solids, and how many places are gone on from, in one step of a search. */
const LAYS = WIDE * 4;
const BARS = 256;
const GOES = 48;

/** What lies or stands on the floor and cannot be walked through: a line with a width. */
export interface Solid {
	a: Spot;
	b: Spot;
	r: number;
}

interface Trail {
	to: Spot;
	spots: Spot[] | null;
	age: number;
}

/** The ways about the player, round walls, shut doors, what stands about and what has fallen: A* over a grid. */
export class Ways {
	private readonly all = new Uint8Array(ALL).fill(SHUT);
	/** The same with what only some are kept out by as walls, and whether there is any. */
	private readonly held = new Uint8Array(ALL);
	private holds = false;
	/** The one of them that ways are looked for in. */
	private cost = this.all;
	private readonly open = new Uint8Array((2 * Math.ceil(FAR / PER) + 4) ** 2);
	/** How high the floor is at each place, where it is not the same everywhere. */
	private readonly high = new Float32Array(ALL);
	private uneven = false;
	private readonly gone = new Float32Array(ALL);
	private readonly guess = new Float32Array(ALL);
	private readonly from = new Int32Array(ALL);
	private readonly done = new Uint8Array(ALL);
	private readonly heap: number[] = [];
	private trails = new WeakMap<object, Trail>();
	private x0 = NaN;
	private z0 = NaN;
	private age = Infinity;

	constructor(private readonly warren: Pick<Warren, 'open' | 'props' | 'swung'> & Partial<Pick<Warren, 'bends' | 'fixtures' | 'barriers' | 'bed'>>) {}

	/** `solids` cannot be walked through, and are only asked for when the ways are found again; `about` are those standing, whom it is better to go round; `bars` stop only who is `barred`. */
	update(dt: number, middle: Spot, solids: Solid[] | (() => Solid[]) = [], about: Spot[] = [], bars: () => Solid[] = () => []): void {
		const [x0, z0] = [Math.floor(middle.x / STEP) - FAR, Math.floor(middle.z / STEP) - FAR];
		this.age += dt;
		if (x0 === this.x0 && z0 === this.z0 && this.age < TRUST) return;
		whole(this.lay(middle, solids, about));
		const all = bars();
		this.holds = all.length > 0;
		if (!this.holds) return;
		this.held.set(this.all);
		for (const { a, b, r } of all) this.near(a, b, r + CLEAR, (i) => (this.held[i] = SHUT));
	}

	/** What `does` finds for one whom the bars stop. */
	barred<T>(does: () => T): T {
		if (this.holds) this.cost = this.held;
		try {
			return does();
		} finally {
			this.cost = this.all;
		}
	}

	/** The same whatever was known, a step at a time. */
	*lay(middle: Spot, solids: Solid[] | (() => Solid[]) = [], about: Spot[] = []): Search<void> {
		const [x0, z0] = [Math.floor(middle.x / STEP) - FAR, Math.floor(middle.z / STEP) - FAR];
		[this.x0, this.z0, this.age] = [x0, z0, 0];
		const { cost, open, warren } = this;
		const size = Math.sqrt(open.length);
		const [cx, cz] = [Math.floor(x0 / PER) - 1, Math.floor(z0 / PER) - 1];
		for (let z = 0; z < size; z++) for (let x = 0; x < size; x++) open[z * size + x] = !warren.open(cx + x, cz + z) ? 0 : warren.bends?.(cx + x, cz + z) ? 2 : 1;
		const is = (x: number, z: number) => open[(Math.floor(z / CELL) - cz) * size + Math.floor(x / CELL) - cx];
		this.uneven = !!warren.bed && open.some((o, i) => o === 1 && warren.bed!(cx + (i % size), cz + Math.floor(i / size), (cz + Math.floor(i / size) + 0.5) * CELL) > 0);
		const floor = (x: number, z: number) => (is(x, z) ? warren.bed!(Math.floor(x / CELL), Math.floor(z / CELL), z) : 0);
		for (let i = 0; i < ALL; i++) {
			if (i % LAYS === LAYS - 1) yield;
			const { x, z } = this.at(i);
			this.high[i] = this.uneven ? floor(x, z) : 0;
			cost[i] = is(x - CLEAR, z - CLEAR) && is(x + CLEAR, z - CLEAR) && is(x - CLEAR, z + CLEAR) && is(x + CLEAR, z + CLEAR) ? (is(x, z) === 2 ? BEND : 0) : SHUT;
		}
		// The foot of a cliff is a wall.
		if (this.uneven) for (let i = 0; i < ALL; i++) {
			if (cost[i] === SHUT) continue;
			const { x, z } = this.at(i);
			if ([-CLEAR, CLEAR].some((dx) => [-CLEAR, CLEAR].some((dz) => floor(x + dx, z + dz) > this.high[i] + CLIMBS))) cost[i] = SHUT;
		}
		for (const p of warren.props(middle, (FAR + 1) * STEP)) {
			if (warren.swung(p)) continue;
			const [w, d] = girth(p).map((s) => s / 2 + CLEAR);
			this.each(p.x - w, p.z - d, p.x + w, p.z + d, (i) => (cost[i] = Math.max(cost[i], p.kind === 'door' ? DOOR : SHUT)));
		}
		for (const f of warren.fixtures?.(middle, (FAR + 1) * STEP) ?? []) {
			for (const { lo, hi } of warren.barriers!(f)) this.each(lo.x - CLEAR, lo.z - CLEAR, hi.x + CLEAR, hi.z + CLEAR, (i) => (cost[i] = SHUT));
		}
		for (const { x, z } of about) this.near({ x, z }, { x, z }, ABOUT, (i) => (cost[i] = Math.max(cost[i], BESIDE)));
		let n = 0;
		for (const { a, b, r } of typeof solids === 'function' ? solids() : solids) {
			this.near(a, b, r + CLEAR, (i) => (cost[i] = SHUT));
			if (++n % BARS === 0) yield;
		}
	}

	/** Whether there is a drop or a cliff between two places beside each other. */
	private sheer(a: number, b: number): boolean {
		return this.uneven && Math.abs(this.high[a] - this.high[b]) > CLIMBS;
	}

	private at(i: number): Spot {
		return { x: (this.x0 + (i % WIDE) + 0.5) * STEP, z: (this.z0 + Math.floor(i / WIDE) + 0.5) * STEP };
	}

	private each(xa: number, za: number, xb: number, zb: number, does: (i: number) => void): void {
		const [x0, x1] = [Math.max(0, Math.ceil(xa / STEP - 0.5) - this.x0), Math.min(WIDE - 1, Math.floor(xb / STEP - 0.5) - this.x0)];
		const [z0, z1] = [Math.max(0, Math.ceil(za / STEP - 0.5) - this.z0), Math.min(WIDE - 1, Math.floor(zb / STEP - 0.5) - this.z0)];
		for (let z = z0; z <= z1; z++) for (let x = x0; x <= x1; x++) does(z * WIDE + x);
	}

	private near(a: Spot, b: Spot, r: number, does: (i: number) => void): void {
		const [wx, wz] = [b.x - a.x, b.z - a.z];
		const long = wx * wx + wz * wz;
		this.each(Math.min(a.x, b.x) - r, Math.min(a.z, b.z) - r, Math.max(a.x, b.x) + r, Math.max(a.z, b.z) + r, (i) => {
			const p = this.at(i);
			const k = long ? Math.min(1, Math.max(0, ((p.x - a.x) * wx + (p.z - a.z) * wz) / long)) : 0;
			if (Math.hypot(p.x - a.x - wx * k, p.z - a.z - wz * k) < r) does(i);
		});
	}

	/** Whether any of the four places whose middles are nearest a spot, about it, is shut. */
	private walls({ x, z }: Spot): boolean {
		const i = Math.floor(x / STEP - 0.5) - this.x0;
		const k = Math.floor(z / STEP - 0.5) - this.z0;
		for (let dk = 0; dk < 2; dk++) for (let di = 0; di < 2; di++) if (i + di >= 0 && k + dk >= 0 && i + di < WIDE && k + dk < WIDE && this.cost[(k + dk) * WIDE + i + di] === SHUT) return true;
		return false;
	}

	private index({ x, z }: Spot): number {
		const [i, k] = [Math.floor(x / STEP) - this.x0, Math.floor(z / STEP) - this.z0];
		return i < 0 || k < 0 || i >= WIDE || k >= WIDE ? -1 : k * WIDE + i;
	}

	/** Whether a place is so near the player that ways are known from it. */
	knows(p: Spot): boolean {
		return this.index(p) >= 0;
	}

	/** The nearest place to `p` that can be stood on, or -1. */
	private settle(p: Spot, most: number): number {
		const own = this.index(p);
		if (own < 0 || this.cost[own] <= most) return own;
		let [best, least] = [-1, Infinity];
		const r = OFF * STEP;
		this.each(p.x - r, p.z - r, p.x + r, p.z + r, (i) => {
			if (this.cost[i] > most || this.sheer(own, i)) return;
			const at = this.at(i);
			const far = Math.hypot(at.x - p.x, at.z - p.z);
			if (far < least) [best, least] = [i, far];
		});
		return best;
	}

	/** Whether someone can go straight from `a` to `b`, with nothing to go round that is worth more than `most`. Whoever is right by `a` is no matter: that is also they themselves. */
	clear(a: Spot, b: Spot, most = 0, opens = false): boolean {
		const steps = Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / (STEP / 2));
		// Further than the map goes, or a place that is not finite, whose steps would never end.
		if (!(steps <= ALL)) return false;
		let was = this.index(a);
		for (let i = 1; i <= steps; i++) {
			const by = (Math.hypot(b.x - a.x, b.z - a.z) * i) / steps < ABOUT + STEP / 4;
			const p = { x: a.x + ((b.x - a.x) * i) / steps, z: a.z + ((b.z - a.z) * i) / steps };
			const k = this.index(p);
			if (k < 0 || (this.cost[k] > (by ? BESIDE : most) && !(opens && this.cost[k] === BEND)) || (was >= 0 && this.sheer(was, k))) return false;
			// A wall in any of the four places about it, or a body off the middle of its place clips the corner.
			if (most < SHUT && this.walls(p)) return false;
			was = k;
		}
		return true;
	}

	/** Whether nothing that stands still is between two places. */
	free(a: Spot, b: Spot): boolean {
		return this.clear(a, b, BESIDE);
	}

	private push(i: number): void {
		const { guess, heap } = this;
		let k = heap.push(i) - 1;
		while (k > 0) {
			const up = (k - 1) >> 1;
			if (guess[heap[up]] <= guess[i]) break;
			heap[k] = heap[up];
			k = up;
		}
		heap[k] = i;
	}

	private pop(): number {
		const { guess, heap } = this;
		const top = heap[0];
		const last = heap.pop()!;
		if (!heap.length) return top;
		let k = 0;
		for (;;) {
			let down = 2 * k + 1;
			if (down >= heap.length) break;
			if (down + 1 < heap.length && guess[heap[down + 1]] < guess[heap[down]]) down++;
			if (guess[heap[down]] >= guess[last]) break;
			heap[k] = heap[down];
			k = down;
		}
		heap[k] = last;
		return top;
	}

	/** The places to go by from `a` to `b`, or null if there is no way; `opens` is for whoever opens doors. */
	find(a: Spot, b: Spot, opens = false): Spot[] | null {
		return whole(this.seek(a, b, opens));
	}

	/** The same, a step at a time. */
	*seek(a: Spot, b: Spot, opens = false): Search<Spot[] | null> {
		const most = opens ? DOOR : BEND - 1;
		const [first, last] = [this.settle(a, most), this.settle(b, most)];
		if (first < 0 || last < 0) return null;
		const { cost, done, from, gone, guess, heap } = this;
		gone.fill(Infinity);
		done.fill(0);
		heap.length = 0;
		const [tx, tz] = [last % WIDE, Math.floor(last / WIDE)];
		const left = (x: number, z: number) => {
			const [dx, dz] = [Math.abs(x - tx), Math.abs(z - tz)];
			return ALONG * Math.max(dx, dz) + (ASLANT - ALONG) * Math.min(dx, dz);
		};
		gone[first] = 0;
		from[first] = -1;
		this.push(first);
		for (let n = 1; heap.length; n++) {
			if (n % GOES === 0) yield;
			const i = this.pop();
			if (i === last) break;
			if (done[i]) continue;
			done[i] = 1;
			const [x, z] = [i % WIDE, Math.floor(i / WIDE)];
			for (const [dx, dz, long] of ROUND) {
				if (x + dx < 0 || z + dz < 0 || x + dx >= WIDE || z + dz >= WIDE) continue;
				const to = i + dz * WIDE + dx;
				if (done[to] || cost[to] > most || this.sheer(i, to) || (dx && dz && (cost[i + dx] > most || cost[i + dz * WIDE] > most))) continue;
				const much = gone[i] + long + (cost[to] === DOOR ? LATCH : cost[to] === BEND ? 0 : cost[to]);
				if (much >= gone[to]) continue;
				gone[to] = much;
				guess[to] = much + left(x + dx, z + dz);
				from[to] = i;
				this.push(to);
			}
		}
		if (gone[last] === Infinity) return null;
		const spots: Spot[] = [];
		for (let i = last; i >= 0; i = from[i]) spots.push(this.at(i));
		return spots.reverse();
	}

	/**
	 * A place some way on from `at` for whoever goes ahead of someone who goes along `yaw`: as far as `most` metres by the way there,
	 * through doors and round corners, rather than back past them. Null where there is nowhere on from here.
	 */
	ahead(at: Spot, yaw: number, most: number): Spot | null {
		const first = this.settle(at, DOOR);
		if (first < 0) return null;
		const { cost, done, from } = this;
		done.fill(0);
		const [dx, dz] = [-Math.sin(yaw), -Math.cos(yaw)];
		// Steps from the first, held in `from`; they spread evenly, so a plain queue will do.
		const queue = [first];
		[done[first], from[first]] = [1, 0];
		let [best, much]: [Spot | null, number] = [null, WORTH];
		for (let k = 0; k < queue.length; k++) {
			const i = queue[k];
			const [x, z] = [i % WIDE, Math.floor(i / WIDE)];
			const p = this.at(i);
			const [ox, oz] = [p.x - at.x, p.z - at.z];
			const off = Math.hypot(ox, oz);
			const along = off ? (ox * dx + oz * dz) / off : 0;
			const long = from[i] * STEP;
			const tight = AROUND.filter(([a, b]) => (cost[i + a * 2 + b * 2 * WIDE] ?? SHUT) === SHUT).length;
			const worth = long * (along + ONWARD) - tight * HUGS;
			if (long >= NIGH && cost[i] < BEND && worth > much) [best, much] = [p, worth];
			if (long >= most) continue;
			for (const [a, b] of AROUND) {
				const to = i + b * WIDE + a;
				if (x + a < 0 || z + b < 0 || x + a >= WIDE || z + b >= WIDE || done[to] || cost[to] > DOOR || cost[to] === BEND || this.sheer(i, to)) continue;
				[done[to], from[to]] = [1, from[i] + 1];
				queue.push(to);
			}
		}
		return best;
	}

	/** The shut door that `who`, at `at`, has come up to on their way. */
	door(who: object, at: Spot): Prop | null {
		const by = this.trails.get(who)?.spots?.find((p) => Math.hypot(p.x - at.x, p.z - at.z) < AT_HAND && this.cost[this.index(p)] === DOOR);
		if (!by) return null;
		const off = (p: Spot) => Math.hypot(p.x - by.x, p.z - by.z);
		return this.warren.props(by, CELL).filter((p) => p.kind === 'door' && !this.warren.swung(p)).sort((a, b) => off(a) - off(b))[0] ?? null;
	}

	/** Which way `who` is to walk from `at` to get to `to`, or null if they are there or there is no way. */
	way(who: object, dt: number, at: Spot, to: Spot, opens = false): Vector3 | null {
		const toward = (p: Spot) => {
			const way = new Vector3(p.x - at.x, 0, p.z - at.z);
			return way.lengthSq() > 1e-6 ? way.normalize() : null;
		};
		// The last of it is closer work than the grid's, up to someone's very side.
		if (this.clear(at, to, Math.hypot(to.x - at.x, to.z - at.z) < NIGH ? BESIDE : 0, opens)) {
			this.trails.delete(who);
			return toward(to);
		}
		let trail = this.trails.get(who);
		if (trail) trail.age += dt;
		if (!trail || trail.age > KEEPS || Math.hypot(trail.to.x - to.x, trail.to.z - to.z) > MOVED) this.trails.set(who, (trail = { to: { x: to.x, z: to.z }, spots: this.find(at, to, opens), age: 0 }));
		const { spots } = trail;
		if (!spots) return null;
		const nearest = spots.reduce((best, p, i) => (Math.hypot(p.x - at.x, p.z - at.z) < Math.hypot(spots[best].x - at.x, spots[best].z - at.z) ? i : best), 0);
		// At the end of what can be walked.
		if (nearest === spots.length - 1 && Math.hypot(spots[nearest].x - at.x, spots[nearest].z - at.z) < STEP / 2) return null;
		for (let i = spots.length - 1; i > nearest; i--) if (this.clear(at, spots[i], 0, opens)) return toward(spots[i]);
		return toward(spots[Math.min(spots.length - 1, nearest + 1)]);
	}
}
