import { BufferAttribute, BufferGeometry, DataTexture, IcosahedronGeometry, Mesh, RedFormat, Vector3, type ShaderMaterial } from 'three';
import type { Bead, Source, Spray } from './blood';
import { scene, surface } from './psx';

/** How far off blood is drawn from, in metres. */
export const REACHES = 6;
/** The most that can be held: a ball as wide as a hand is long. */
export const FULL = 5e-3;
/** How many streams run at once, and how fast each drains what it is on, in cubic metres a second. */
const STREAMS = 18;
const FLOW = 9e-4;
const NODES = 14;
const SIDES = 5;
/** How fast a stream's head and tail travel its length, in lengths a second. */
const CLIMB = 2.6;
/** How much of what bursts on something is used up by it. */
export const SPENT = 0.4;
/** How fast it all comes with next to nothing about, and with three times what can be held. */
const HASTE = [0.75, 2];
/** How far it goes straight off what it is on, in metres, so as to be clear of a body. */
const CLEARS = 0.45;
const UP = new Vector3(0, 1, 0);
const LEAVE = 3;
/** How long after one stream starts the next may, in seconds. */
const AFTER = 0.025;
/** The most beads in the air, how long one swells on the skin before it comes off, in seconds, and how many corners it has. */
const MOTES = 200;
const SWELLS = 0.18;
const STAR = [[1, 0, 0], [0, 1, 0], [-1, 0, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/** The radius of a ball of `v`. */
export const ball = (v: number) => Math.cbrt((v * 3) / (4 * Math.PI));

/** How many sword blows a spike of `v` is worth: a full one, less what it trails on the way, takes off any limb there is. */
export const harm = (v: number) => 0.5 + 3.5 * Math.min(1, v / (FULL * 0.85));
/** How far a spike's point is ahead of its middle, and how thin it is, for a ball 1 in radius of as much blood. */
const POINT = 22;
const THIN = 0.55;

interface Stream {
	source: Source | null;
	root: Vector3;
	/** The way off what it comes out of. */
	out: Vector3;
	/** How far along its way its head and tail are, 0 at the source and 1 at the hand. */
	head: number;
	tail: number;
	/** What is in it, on its way. */
	held: number;
	nodes: Vector3[];
	speeds: Vector3[];
	turn: number;
	side: number;
}

/** A bead on its way from a skin to the ball. */
interface Mote extends Bead {
	p: Vector3;
	speed: Vector3;
	age: number;
	turn: number;
}

/** What is in a spike's way. `keep` is how much of it goes on through. */
export interface Met {
	at: Vector3;
	normal: Vector3;
	keep?: number;
}

/** What a thrown spike met. */
export interface Hit {
	at: Vector3;
	way: Vector3;
	volume: number;
}

/**
 * Blood Spike: blood called out of whatever it lies on, gathered over the hand, drawn to a point as it fills, and thrown. What comes off the
 * floor is what is in the streams and the ball, and what a throw does not use up lands somewhere again.
 */
export class Draw {
	readonly streams: Mesh;
	readonly ball: Mesh;
	readonly beads: Mesh;
	private motes: Mote[] = [];
	/** How long until another stream may start. */
	private wait = 0;
	private haste = 1;
	/** How much the ball holds. */
	volume = 0;
	calling = false;
	private readonly all: Stream[] = Array.from({ length: STREAMS }, (_, i) => ({
		source: null,
		root: new Vector3(),
		out: new Vector3(0, 1, 0),
		head: 0,
		tail: 1,
		held: 0,
		nodes: Array.from({ length: NODES }, () => new Vector3()),
		speeds: Array.from({ length: NODES }, () => new Vector3()),
		turn: i * 2.4,
		side: i % 2 ? 1 : -1,
	}));
	private readonly at = new Vector3();
	private readonly speed = new Vector3();
	private thrown = false;
	/** 0 a ball, 1 a spike, and the way its point goes. */
	private sharp = 0;
	private readonly point = new Vector3(0, 0, -1);
	private readonly aim = new Vector3(0, 0, -1);
	private readonly wet = { mask: { value: new DataTexture(new Uint8Array([125, 0, 0, 0]), 1, 1, RedFormat) }, born: { value: 0 } };
	private readonly round: Float32Array;

	/** `find` gives the next thing to draw from, or null. */
	constructor(
		private readonly find: () => Source | null,
		/** What it sheds goes into the air of the place it is in. */
		private readonly spray: () => Spray,
	) {
		this.wet.mask.value.needsUpdate = true;
		const look = surface({ blood: this.wet, glow: 0.12 });
		const g = new BufferGeometry();
		const count = STREAMS * NODES * SIDES;
		g.setAttribute('position', new BufferAttribute(new Float32Array(count * 3), 3));
		g.setAttribute('normal', new BufferAttribute(new Float32Array(count * 3), 3));
		g.setAttribute('uv', new BufferAttribute(new Float32Array(count * 2), 2));
		const index: number[] = [];
		for (let s = 0; s < STREAMS; s++)
			for (let n = 0; n + 1 < NODES; n++)
				for (let k = 0; k < SIDES; k++) {
					const at = (i: number, j: number) => (s * NODES + i) * SIDES + (j % SIDES);
					index.push(at(n, k), at(n, k + 1), at(n + 1, k + 1), at(n, k), at(n + 1, k + 1), at(n + 1, k));
				}
		g.setIndex(index);
		this.streams = new Mesh(g, look);
		const sphere = new IcosahedronGeometry(1, 3);
		this.round = Float32Array.from(sphere.getAttribute('position').array);
		this.ball = new Mesh(sphere, look);
		const many = new BufferGeometry();
		for (const name of ['position', 'normal']) many.setAttribute(name, new BufferAttribute(new Float32Array(MOTES * STAR.length * 3), 3));
		many.setAttribute('uv', new BufferAttribute(new Float32Array(MOTES * STAR.length * 2), 2));
		many.setIndex(Array.from({ length: MOTES }, (_, i) => [0, 1, 2, 3].flatMap((k) => [k, (k + 1) % 4, 4, (k + 1) % 4, k, 5]).map((k) => i * STAR.length + k)).flat());
		this.beads = new Mesh(many, look);
		for (const m of [this.streams, this.ball, this.beads]) {
			m.frustumCulled = false;
			m.visible = false;
		}
	}

	/** All it has charge of, in the ball and on the way to it. */
	get total(): number {
		return this.volume + this.all.reduce((sum, s) => sum + s.held, 0) + this.motes.reduce((sum, m) => sum + m.volume, 0);
	}

	/** 0 while it is a ball, and 1 drawn right out to a spike. */
	get drawn(): number {
		return this.sharp;
	}

	/** Where the ball is. */
	get centre(): Vector3 {
		return this.at;
	}

	/** `look` is the way it would go if it were let go, and `about` how much there is to draw on: the more, the faster it comes. */
	call(hand: Vector3, look: Vector3, about = FULL): void {
		if (this.thrown) return;
		if (!this.calling) this.haste = HASTE[0] + (HASTE[1] - HASTE[0]) * Math.min(1, about / FULL / 3);
		this.aim.copy(look).normalize();
		if (!this.volume) {
			this.at.copy(hand);
			this.speed.set(0, 0, 0);
			this.sharp = 0;
			this.point.copy(this.aim);
		}
		this.calling = true;
	}

	/** Lets go: the ball flies the way of `look`, and what had not reached it falls. */
	release(look: Vector3): void {
		if (!this.calling) return;
		this.calling = false;
		for (const s of this.all) {
			if (s.held > 0) for (let n = 1; n < NODES; n += 4) this.spray().shed(s.nodes[n], s.speeds[n].clone().multiplyScalar(0.3), 0.3, s.held / Math.ceil((NODES - 1) / 4));
			Object.assign(s, { source: null, held: 0, head: 0, tail: 1 });
		}
		for (const m of this.motes) this.spray().shed(m.p, m.speed.clone().multiplyScalar(0.3), 0.3, m.volume);
		this.motes = [];
		if (this.volume <= 0) return;
		this.thrown = true;
		this.speed.copy(look).normalize().multiplyScalar(13 + 7 * Math.min(1, this.volume / FULL));
		this.speed.y += 0.3;
	}

	/** `meets` gives where a ball of radius `r` going between two points first touches something. Returns what a thrown one hit. */
	update(dt: number, hand: Vector3, meets: (from: Vector3, to: Vector3, r: number) => Met | null): Hit | null {
		this.wet.born.value = scene.uNow.value;
		let hit: Hit | null = null;
		const form = this.thrown ? 1 : Math.min(1, this.volume / FULL) ** 0.7 * 0.95;
		this.sharp += (form - this.sharp) * (1 - Math.exp(-dt * (this.thrown ? 30 : 5)));
		if (this.thrown) hit = this.fly(dt, meets);
		else {
			this.hover(dt, hand);
			this.wait -= dt;
			if (this.calling) for (const s of this.all) this.run(s, dt);
			this.drift(dt);
		}
		this.streams.visible = this.calling && this.all.some((s) => s.held > 0);
		if (this.streams.visible) this.shapeStreams();
		this.beads.visible = this.motes.length > 0;
		if (this.beads.visible) this.shapeBeads();
		this.ball.visible = this.volume > 1e-6;
		if (this.ball.visible) this.shapeBall();
		return hit;
	}

	dispose(): void {
		for (const m of [this.streams, this.ball, this.beads]) {
			m.removeFromParent();
			m.geometry.dispose();
		}
		(this.ball.material as ShaderMaterial).dispose();
		this.wet.mask.value.dispose();
	}

	private fly(dt: number, meets: (from: Vector3, to: Vector3, r: number) => Met | null): Hit | null {
		this.speed.y -= 2 * dt;
		this.point.copy(this.speed).normalize();
		const to = this.at.clone().addScaledVector(this.speed, dt);
		const r = ball(this.volume);
		// Its point gets there first.
		const met = meets(this.at, to.clone().addScaledVector(this.point, r * POINT * THIN * this.sharp * 0.8), r * (1 - 0.5 * this.sharp));
		if (!met) {
			const drip = this.volume * Math.min(0.5, dt * 0.3);
			this.spray().shed(this.at, this.speed.clone().multiplyScalar(0.35), 0.35, drip);
			this.volume -= drip;
			this.at.copy(to);
			return null;
		}
		const hit = { at: met.at.clone(), way: this.speed.clone().normalize(), volume: this.volume };
		// It bursts back off what it hit, and keeps some of the way it was going.
		const off = met.normal.clone().multiplyScalar(1.6 + this.speed.dot(met.normal) * -0.08).addScaledVector(this.speed, 0.12);
		const keep = Math.min(this.volume, met.keep ?? 0);
		this.spray().shed(met.at.clone().addScaledVector(met.normal, 0.03), off, 2.6, (this.volume - keep) * (1 - SPENT));
		this.volume = keep;
		this.thrown = keep > 0;
		if (this.thrown) this.at.copy(to);
		return hit;
	}

	/** The ball trails the hand, as something heavy on a short line. */
	private hover(dt: number, hand: Vector3): void {
		this.speed.addScaledVector(hand.clone().sub(this.at), 140 * dt).multiplyScalar(Math.exp(-dt * 13));
		this.at.addScaledVector(this.speed, dt);
		this.point.lerp(this.aim, 1 - Math.exp(-dt * 16)).normalize();
		// Let go of while it was too small to throw, or with nothing left to hold it.
		if (!this.calling && this.volume > 0) {
			this.spray().shed(this.at, this.speed, 0.4, this.volume);
			this.volume = 0;
		}
	}

	private run(s: Stream, dt: number): void {
		const room = FULL - this.total;
		if (!s.source && s.held <= 0 && room > FLOW * 0.05 && this.wait <= 0) {
			const found = this.find();
			const from = found?.at();
			if (found && from) {
				this.wait = AFTER;
				Object.assign(s, { source: found, head: 0, tail: 0 });
				s.root.copy(from);
				for (const n of s.nodes) n.copy(from);
				for (const v of s.speeds) v.set(0, 0, 0);
			}
		}
		if (s.source) {
			const from = s.source.at();
			const got = from ? s.source.take(Math.min((s.source.flow ?? FLOW) * this.haste * dt, Math.max(0, room))) : 0;
			if (from) {
				s.root.copy(from);
				s.out.copy(s.source.out?.() ?? UP);
				// Out of the under side of something it comes round it, not down through the floor.
				s.out.setY(Math.max(0, s.out.y));
				if (s.out.length() < 0.3) s.out.copy(UP);
				s.out.normalize();
			}
			s.held += got;
			for (const b of s.source.beads?.() ?? []) {
				if (this.motes.length < MOTES) this.motes.push({ ...b, p: b.at(), speed: new Vector3(), age: 0, turn: Math.random() * 6.3 });
				else s.held += b.volume;
			}
			// A frame in which no time passed takes nothing, and means nothing by it.
			if (!from || (dt > 0 && got <= 0)) s.source = null;
		}
		if (s.held <= 0) return;
		s.head = Math.min(1, s.head + CLIMB * this.haste * dt * (0.35 + s.head));
		if (!s.source) s.tail = Math.min(1, s.tail + LEAVE * this.haste * dt * (0.2 + s.tail));
		if (s.head >= 1) {
			const given = s.tail >= 1 ? s.held : Math.min(s.held, (s.held * dt) / 0.25);
			s.held -= given;
			this.volume += given;
		}
		const want = new Vector3();
		s.nodes.forEach((p, n) => {
			this.way(s, s.tail + ((s.head - s.tail) * n) / (NODES - 1), want);
			// The root holds to what it comes out of; further on it lags and swings.
			const stiff = n ? 170 : 900;
			s.speeds[n].addScaledVector(want.sub(p), stiff * dt).multiplyScalar(Math.exp(-dt * (n ? 15 : 45)));
			p.addScaledVector(s.speeds[n], dt);
		});
		// Evened out, or the nodes that lag would fold it into elbows.
		for (let n = 1; n < NODES - 1; n++) s.nodes[n].lerp(want.copy(s.nodes[n - 1]).add(s.nodes[n + 1]).multiplyScalar(0.5), 1 - Math.exp(-dt * 22));
	}

	/** Beads swell where they stand, come off, and swirl in to the ball, quicker the longer they have been on the way. */
	private drift(dt: number): void {
		const [to, round] = [new Vector3(), new Vector3()];
		this.motes = this.motes.filter((m) => {
			m.age += dt;
			const up = m.age - SWELLS;
			if (up < 0) {
				m.p.copy(m.at());
				m.speed.copy(m.out).multiplyScalar(0.5).setY(m.out.y * 0.5 + 0.35);
				return true;
			}
			to.copy(this.at).sub(m.p);
			const far = to.length();
			const fast = (0.8 + up * 7) * this.haste;
			if (far < ball(this.volume) + 0.03 + fast * dt) {
				this.volume += m.volume;
				return false;
			}
			to.divideScalar(far);
			round.set(to.z, 0, -to.x).multiplyScalar(Math.cos(m.turn + up * 5)).setY(Math.sin(m.turn + up * 5) * 0.8);
			// It swings wide at first, and then goes straight for the hand.
			to.addScaledVector(round, 0.9 * Math.min(1, far) * Math.exp(-up * 1.8)).multiplyScalar(fast);
			m.speed.lerp(to, 1 - Math.exp(-dt * (2 + up * 11)));
			m.p.addScaledVector(m.speed, dt);
			return true;
		});
	}

	/** Each is round while it stands, and drawn out the way it goes once it is off. */
	private shapeBeads(): void {
		const g = this.beads.geometry;
		const [position, normal] = ['position', 'normal'].map((name) => g.getAttribute(name) as BufferAttribute);
		const [side, up, way, out] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
		this.motes.forEach((m, i) => {
			const fast = m.speed.length();
			way.copy(m.speed).divideScalar(fast || 1);
			side.set(Math.abs(way.y) > 0.9 ? 1 : 0, Math.abs(way.y) > 0.9 ? 0 : 1, 0).cross(way).normalize();
			up.copy(way).cross(side);
			const swollen = Math.min(1, m.age / SWELLS);
			const long = 1 + Math.min(2.5, Math.max(0, m.age - SWELLS) * fast * 1.5);
			const r = Math.max(0.011, ball(m.volume) * 1.8) * swollen * (2 - swollen) * (1 + 0.12 * Math.sin(m.turn + m.age * 19));
			STAR.forEach(([x, y, z], k) => {
				out.copy(side).multiplyScalar(x).addScaledVector(up, y).addScaledVector(way, z);
				const at = i * STAR.length + k;
				normal.setXYZ(at, out.x, out.y, out.z);
				out.copy(side).multiplyScalar(x / Math.sqrt(long)).addScaledVector(up, y / Math.sqrt(long)).addScaledVector(way, z * long);
				position.setXYZ(at, m.p.x + out.x * r, m.p.y + out.y * r, m.p.z + out.z * r);
			});
		});
		g.setDrawRange(0, this.motes.length * 24);
		position.needsUpdate = normal.needsUpdate = true;
	}

	/** Where a stream goes: straight off what it is on, and up if that is the floor, then round and in to the ball. */
	private way(s: Stream, t: number, out: Vector3): Vector3 {
		const { root, out: off } = s;
		const level = Math.max(0, off.y);
		const up = (root.y + off.y * CLEARS + 0.1) * (1 - level) + (Math.max(root.y, this.at.y) * 0.55 + 0.35) * level;
		const [a, b, c, d] = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3];
		const [dx, dz] = [this.at.x - root.x, this.at.z - root.z];
		const far = Math.hypot(dx, dz) || 1;
		out.set(root.x * (a + b) + off.x * CLEARS * b + (root.x + dx * 0.55) * c + this.at.x * d, root.y * a + up * b + (this.at.y + 0.25) * c + this.at.y * d, root.z * (a + b) + off.z * CLEARS * b + (root.z + dz * 0.55) * c + this.at.z * d);
		const twist = s.turn + t * 7 * s.side - scene.uNow.value * 3;
		const wide = Math.sin(Math.PI * t) * Math.min(0.22, 0.09 * far);
		out.x += (-dz / far) * Math.cos(twist) * wide;
		out.z += (dx / far) * Math.cos(twist) * wide;
		out.y += Math.sin(twist) * wide * 0.7;
		return out;
	}

	private shapeStreams(): void {
		const g = this.streams.geometry;
		const [position, normal] = ['position', 'normal'].map((name) => g.getAttribute(name) as BufferAttribute);
		const [along, side, up, out] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
		const now = scene.uNow.value;
		this.all.forEach((s, i) => {
			const long = s.nodes.reduce((sum, p, n) => (n ? sum + p.distanceTo(s.nodes[n - 1]) : 0), 0);
			const thick = s.held > 0 ? Math.min(0.034, Math.max(0.009, Math.sqrt(s.held / Math.PI / Math.max(0.15, long)) * 2.2)) : 0;
			s.nodes.forEach((p, n) => {
				along.copy(s.nodes[Math.min(NODES - 1, n + 1)]).sub(s.nodes[Math.max(0, n - 1)]);
				if (along.lengthSq() < 1e-10) along.set(0, 1, 0);
				along.normalize();
				side.set(Math.abs(along.y) > 0.9 ? 1 : 0, Math.abs(along.y) > 0.9 ? 0 : 1, 0).cross(along).normalize();
				up.copy(along).cross(side);
				const t = n / (NODES - 1);
				// Swells run along it to the hand; a free end is drawn to a point.
				const swell = 1 + 0.45 * Math.sin(t * 11 - now * 13 + s.turn);
				const ends = Math.min(1, (t * 5 + (s.source ? 0.9 : 0)) * 1, (1 - t) * 4 + (s.head >= 1 ? 0.8 : 0.05));
				for (let k = 0; k < SIDES; k++) {
					const a = (k / SIDES) * Math.PI * 2;
					out.copy(side).multiplyScalar(Math.cos(a)).addScaledVector(up, Math.sin(a));
					const at = (i * NODES + n) * SIDES + k;
					normal.setXYZ(at, out.x, out.y, out.z);
					// It stands up out of what it is drawn from.
					const r = thick * swell * ends * (s.source ? 1 + 1.1 * Math.exp(-t * 12) : 1);
					position.setXYZ(at, p.x + out.x * r, p.y + out.y * r, p.z + out.z * r);
				}
			});
		});
		position.needsUpdate = normal.needsUpdate = true;
	}

	private shapeBall(): void {
		const g = this.ball.geometry;
		const position = g.getAttribute('position') as BufferAttribute;
		const r = ball(this.volume);
		const now = scene.uNow.value;
		const { sharp } = this;
		const fast = this.speed.length();
		const way = sharp > 0.15 || fast < 1e-3 ? this.point : this.speed.clone().divideScalar(fast);
		const pull = Math.min(0.35, fast * 0.06) * (1 - sharp);
		for (let i = 0; i < position.count; i++) {
			const [x, y, z] = [this.round[i * 3], this.round[i * 3 + 1], this.round[i * 3 + 2]];
			const ripple = 1 + 0.07 * Math.sin(x * 4 + now * 6.1) + 0.06 * Math.sin(y * 5 - now * 7.3 + z * 2) + 0.05 * Math.sin(z * 6 + now * 4.7 + x * 3);
			const along = x * way.x + y * way.y + z * way.z;
			// Drawn out behind and thinner across, so it keeps its size.
			const thin = 1 / Math.sqrt(1 + pull);
			const stretch = along * ((along < 0 ? 1 + pull * 1.6 : 1) - thin);
			const k = r * (1 + (ripple - 1) * (1 - 0.7 * sharp));
			// A spike tapers straight to its point from where the ball is widest.
			const round = Math.sqrt(Math.max(1e-6, 1 - along * along));
			const across = thin + ((along > 0 ? (1 - along) / round : 1) * THIN - thin) * sharp;
			const on = along * thin + stretch;
			const out = on + (along * (along > 0 ? POINT * THIN : 0.9 * THIN) - on) * sharp - along * across;
			position.setXYZ(i, (x * across + way.x * out) * k, (y * across + way.y * out) * k, (z * across + way.z * out) * k);
		}
		g.computeVertexNormals();
		position.needsUpdate = true;
		this.ball.position.copy(this.at);
	}
}
