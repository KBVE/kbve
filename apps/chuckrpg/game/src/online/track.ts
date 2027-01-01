import { DAY, MORNING } from '../clock';
import { HZ } from './zone';

/** Another player, or one who goes with them, as a snapshot has them. */
export interface Seen {
	x: number;
	y: number;
	z: number;
	yaw: number;
	pitch: number;
	air: boolean;
	riding: boolean;
	blows: number;
	step: number;
	guarding: boolean;
	sheathed: boolean;
	/** How many arrows they have loosed, and how far the next is: on the string at a half, and fully drawn at 1. */
	shots: number;
	drawn: number;
	/** Which of `ACTS` they last did, and how many of those there were; and how often they were hurt. */
	act: number;
	acts: number;
	hurts: number;
	dead: boolean;
	/** Whether they are in the dungeon, which has a space of its own. */
	below: boolean;
	/** How much string they would have out to their kite, in metres, or 0 where that is not said, and whether they tug at it. */
	string: number;
	tugs: boolean;
	/** The spelldb key of the spell they last cast, or 0. With one, `drawn` is how far it has gathered. */
	spell: number;
	/** Whether what they raised to fight beside them is on its feet. */
	minion: boolean;
	/** Whether what they do is known, or, as they are far off, only where they are. */
	whole: boolean;
}

/** How many ticks behind the newest snapshot others are shown, so that there is one either side of the moment. */
const BEHIND = 4;
/** Further out than this the clock is set rather than eased, in ticks. */
const LOST = 15;
const KEPT = 12;
/** Further than this between two snapshots nobody went, in metres: they were put there. */
const PUT = 4;
/** How wide one entry of `ZoneClient.others` is. */
export const FIELDS = 25;

/** What one is known by: a player's number, and which of those who go with them it is, or 0. */
export const key = (id: number | string, ally: number | string) => `${id}/${ally}`;
/** Whether that is a player. */
export const plays = (of: string) => of.endsWith('/0');
/** Has the game know where everyone else drawn is, and which of them only go with another player. */
export function heeds<T>(game: { fellows: T[]; trains: T[] }, drawn: ReadonlyMap<string, { of: { at: T } }>): void {
	game.fellows = [...drawn.values()].map(({ of }) => of.at);
	game.trains = [...drawn].filter(([id]) => !plays(id)).map(([, { of }]) => of.at);
}

/** Everyone in `ZoneClient.others`, by what they are known by. */
export const told = (all: ArrayLike<number>): [of: string, seen: Seen][] =>
	Array.from({ length: Math.floor(all.length / FIELDS) }, (_, i) => {
		const [id, ally, x, y, z, yaw, pitch, air, riding, blows, step, guarding, sheathed, shots, drawn, act, acts, hurts, dead, below, string, tugs, spell, minion, whole] = Array.from({ length: FIELDS }, (_, k) => all[i * FIELDS + k]);
		return [key(id, ally), { x, y, z, yaw, pitch, air: !!air, riding: !!riding, blows, step, guarding: !!guarding, sheathed: !!sheathed, shots, drawn, act, acts, hurts, dead: !!dead, below: !!below, string, tugs: !!tugs, spell, minion: !!minion, whole: !!whole }];
	});

/** The hour in the valley at a tick of the zone, the same for all who share it, which goes on from zone to zone. */
export const hour = (tick: number): number => MORNING + (tick * 24) / (DAY * HZ);

/** When the valley's first day began, as in zone/src/server.rs, in milliseconds. */
export const DAWN = Date.UTC(2026, 11, 1);
/** The hour in the valley by this browser's clock, for before the zone has told it. */
export const about = (now = Date.now()): number => hour((Math.max(0, now - DAWN) / 1000) * HZ);
/** The hours that were shown, brought on to those of the zone: nobody sees the sun leap for a little that they were off. */
export const nears = (shown: number, zone: number, dt: number): number => (Math.abs(zone - shown) > 1 ? zone : shown + (zone - shown) * (1 - Math.exp(-dt)));

/** Which moment of the zone others are shown at. It runs evenly however unevenly snapshots come. */
export class Clock {
	now = 0;
	private newest: number | null = null;

	/** Whether the zone has told the time yet. */
	get told(): boolean {
		return this.newest !== null;
	}

	hear(tick: number): void {
		if (this.newest === null) this.now = tick - BEHIND;
		this.newest = Math.max(this.newest ?? 0, tick);
	}

	update(dt: number, hz: number): void {
		if (this.newest === null) return;
		this.now += dt * hz;
		const off = this.newest - BEHIND - this.now;
		this.now += Math.abs(off) > LOST ? off : off * (1 - Math.exp(-dt * 2));
	}
}

/** Where another has been of late. */
export class Track {
	private had: { tick: number; seen: Seen }[] = [];

	hear(tick: number, seen: Seen): void {
		if (this.had.length && tick <= this.had.at(-1)!.tick) return;
		this.had = [...this.had, { tick, seen }].slice(-KEPT);
	}

	/** How they were at a moment, and how fast they went, in metres a tick. */
	at(tick: number): { seen: Seen; vx: number; vz: number } {
		const next = this.had.findIndex((h) => h.tick > tick);
		const b = next < 0 ? this.had.at(-1)! : this.had[next];
		const a = this.had[(next < 0 ? this.had.length : next) - 1];
		if (!a || a === b || Math.hypot(b.seen.x - a.seen.x, b.seen.z - a.seen.z) > PUT) return { seen: b.seen, vx: 0, vz: 0 };
		const k = (tick - a.tick) / (b.tick - a.tick);
		const mix = (p: number, q: number) => p + (q - p) * k;
		const round = Math.atan2(Math.sin(b.seen.yaw - a.seen.yaw), Math.cos(b.seen.yaw - a.seen.yaw));
		return {
			seen: { ...a.seen, x: mix(a.seen.x, b.seen.x), y: mix(a.seen.y, b.seen.y), z: mix(a.seen.z, b.seen.z), yaw: a.seen.yaw + round * k, pitch: mix(a.seen.pitch, b.seen.pitch), drawn: b.seen.spell === a.seen.spell && b.seen.drawn > a.seen.drawn ? mix(a.seen.drawn, b.seen.drawn) : a.seen.drawn },
			vx: (b.seen.x - a.seen.x) / (b.tick - a.tick),
			vz: (b.seen.z - a.seen.z) / (b.tick - a.tick),
		};
	}
}

/** One as the last snapshot had them, and how they went while they were told of in full: null for who is only a dot on the map. */
export interface Known {
	seen: Seen;
	track: Track | null;
}

/** Brings what is known of each up to the snapshot of `tick`. A dot does nothing, so none of it goes into a track: whoever was one would seem to do at once all they ever did. */
export function hears(known: Map<string, Known>, tick: number, all: readonly (readonly [of: string, seen: Seen])[]): void {
	for (const [id, seen] of all) {
		const track = seen.whole ? (known.get(id)?.track ?? new Track()) : null;
		track?.hear(tick, seen);
		known.set(id, { seen, track });
	}
	const there = new Set(all.map(([id]) => id));
	for (const id of known.keys()) if (!there.has(id)) known.delete(id);
}
