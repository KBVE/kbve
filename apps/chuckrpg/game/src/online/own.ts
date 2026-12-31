import type { Walker } from '../walker';
import { heading } from '../heading';
import { HZ, type Zone } from './zone';

const TICK = 1 / HZ;
/** The most ticks made up for after a slow frame. */
const MOST = 6;
/** How far something else has to have put the player for the zone to be told of it, in metres. */
const PUT = 0.05;
/** How quickly what the zone puts right is seen to be, and how far off that is not eased, in metres. */
const EASES = 10;
const FAR = 3;
/** How far from where they asked to come in one is no more who the zone has put there, in metres. */
const OFF = 1;

/** What the player's hands and eyes are at. */
export interface Bearing {
	yaw: number;
	pitch: number;
	blows: number;
	step: number;
	guarding: boolean;
	sheathed: boolean;
	shots: number;
	drawn: number;
	/** Which of `ACTS` they last did, and how many of those there were; and how often they were hurt. */
	act: number;
	acts: number;
	hurts: number;
	dead: boolean;
	/** How much string they would have out to their kite, in metres, or 0 with none, and whether they tug at it. */
	string: number;
	tugs: boolean;
	/** The spelldb key of the spell they last cast, which `drawn` is then of, or 0. */
	spell: number;
	/** Whether what they raised to fight beside them is on its feet. */
	minion: boolean;
}

/** What the hands do, as `ZoneClient.walk` has it. */
const does = (h: Bearing) => Float64Array.of(h.blows, h.step, +h.guarding, +h.sheathed, h.shots, h.drawn, h.act, h.acts, h.hurts, +h.dead, h.string, +h.tugs, h.spell, +h.minion);

interface Spot {
	x: number;
	y: number;
	z: number;
}

/** The player's own feet, stepped by the zone's rules a tick at a time, and shown between ticks. */
export class Own {
	private owed = 0;
	private was: Spot = { x: 0, y: 0, z: 0 };
	private now: Spot = { x: 0, y: 0, z: 0 };
	private slide: Spot = { x: 0, y: 0, z: 0 };
	private shown: Spot | null = null;
	private rise = 0;
	private air = false;
	/** Where they were when the zone was asked for a place. */
	private from: { x: number; z: number } | null = null;

	constructor(
		private readonly zone: Pick<Zone, 'me' | 'walk' | 'ride'>,
		private readonly send: (frame: Uint8Array) => void,
		/** The way that is free of what the zone knows nothing of, for one that is asked for: horses, wolves and shut gates. */
		private readonly free: (at: Spot, dx: number, dz: number, dt: number) => [dx: number, dz: number],
		/** How far over the zone's ground what lies on it is, for feet that high. */
		private readonly lift: (at: Spot) => number,
	) {}

	/** Has it begin anew, with whatever the zone says next. */
	reset(): void {
		this.shown = null;
		this.owed = 0;
	}

	/** The zone is asked for a place at `at`. */
	asks({ x, z }: Spot): void {
		this.from = { x, z };
	}

	/** Has who has just come in be where the zone put them, unless they went elsewhere meanwhile: the page may not know the floor there yet. */
	private comes(feet: Spot): void {
		const { from, now } = this;
		if (from && Math.hypot(feet.x - from.x, feet.z - from.z) > OFF) return;
		const [x, y, z] = [feet.x - now.x, feet.y - now.y, feet.z - now.z];
		if (Math.hypot(x, y, z) < OFF) this.slide = { x, y, z };
		this.shown = { x: feet.x, y: feet.y, z: feet.z };
	}

	/** Whether the zone has them anywhere yet. */
	private read(): boolean {
		const [x, y, z, rise, air] = this.zone.me();
		if (x === undefined) return false;
		this.now = { x, y, z };
		[this.rise, this.air] = [rise, !!air];
		if (!this.shown) {
			this.was = { ...this.now };
			this.slide = { x: 0, y: 0, z: 0 };
		}
		return true;
	}

	/** A snapshot has come, and may have put them somewhere else. */
	heard(): void {
		const { x, y, z } = this.now;
		if (!this.shown || !this.read()) return;
		const [dx, dy, dz] = [x - this.now.x, y - this.now.y, z - this.now.z];
		this.was = { x: this.was.x - dx, y: this.was.y - dy, z: this.was.z - dz };
		if (Math.hypot(dx, dy, dz) < FAR) this.slide = { x: this.slide.x + dx, y: this.slide.y + dy, z: this.slide.z + dz };
	}

	private put({ x, y, z }: Spot, how: Bearing): void {
		this.send(this.zone.ride(x, y, z, heading(how.yaw), how.pitch, does(how)));
		this.read();
		this.was = { ...this.now };
		this.slide = { x: 0, y: 0, z: 0 };
	}

	private ticks(dt: number): number {
		this.owed = Math.min(this.owed + dt, MOST * TICK);
		const n = Math.floor(this.owed / TICK + 1e-6);
		this.owed = Math.max(0, this.owed - n * TICK);
		return n;
	}

	/** Steps `feet`, which want to go `dx`, `dz`. Returns whether it could. */
	walk(feet: Walker, dt: number, dx: number, dz: number, jumps: boolean, how: Bearing): boolean {
		if (!this.shown) {
			if (!this.read()) return false;
			this.comes(feet);
		}
		const { shown } = this;
		const moved = !shown || Math.hypot(feet.x - shown.x, feet.z - shown.z) > PUT;
		let [landed, fell] = [0, this.air ? this.rise : 0];
		for (let n = this.ticks(dt); n > 0; n--) {
			if (moved && !landed && this.shown === shown) {
				this.put(feet, how);
				this.shown = { ...this.now };
				continue;
			}
			this.was = this.now;
			const [x, z] = this.free(this.now, dx, dz, TICK);
			this.send(this.zone.walk(x, z, heading(how.yaw), how.pitch, jumps, does(how)));
			this.read();
			if (this.air) fell = this.rise;
			else if (fell < 0) [landed, fell] = [-fell, 0];
		}
		// Where they were put is theirs until a tick has told the zone.
		if (moved && this.shown === shown) return true;
		const [k, ease] = [this.owed / TICK, Math.exp(-dt * EASES)];
		const { slide, was, now } = this;
		for (const a of ['x', 'y', 'z'] as const) {
			slide[a] *= ease;
			feet[a] = was[a] + (now[a] - was[a]) * k + slide[a];
		}
		if (!this.air) feet.y += this.lift(feet);
		[feet.rise, feet.grounded, feet.landed] = [this.air ? this.rise : 0, !this.air, landed];
		this.shown = { x: feet.x, y: feet.y, z: feet.z };
		return true;
	}

	/** Has the zone leave them where they fell, in the valley. */
	lies(dt: number, how: Bearing): void {
		for (let n = this.ticks(dt); n > 0; n--) this.send(this.zone.walk(0, 0, heading(how.yaw), how.pitch, false, does(how)));
	}

	/** Tells the zone where the player's horse has them, or that they are at `feet` in the dungeon. */
	carried(feet: Spot, dt: number, how: Bearing): void {
		if (!this.shown && !this.read()) return;
		if (this.ticks(dt)) this.put(feet, how);
		this.shown = { x: feet.x, y: feet.y, z: feet.z };
	}
}
