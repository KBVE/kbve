import type { Does } from '../wolf';
import { ZoneCreatureDoes, ZoneCreatureKind } from '../rows';
import type { Zone } from './zone';

/** What beasts do, by the zone's numbers; it has more that only those of the village do. */
const DOES: Partial<Record<number, Does>> = {
	...Object.fromEntries((['idle', 'walk', 'rest', 'howl', 'hunt', 'bite', 'leap', 'shaken', 'home'] as const).map((d) => [ZoneCreatureDoes[d], d])),
	[ZoneCreatureDoes.unspecified]: 'idle',
	[ZoneCreatureDoes.dead]: 'die',
};
const KINDS: Partial<Record<number, 'timber-wolf'>> = { [ZoneCreatureKind.wolf]: 'timber-wolf' };
/** From where the zone numbers those of the village. */
const FIRST = 1000;
const { down: DOWN, abed: ABED } = ZoneCreatureDoes;
/** What one of the village takes until they go down, as the zone counts it. */
const VIGOUR = 40;
/** How wide one entry of `ZoneClient.creatures` is, and one of `ZoneClient.bites`. */
const [FIELDS, BITE] = [9, 5];
const KEPT = 12;
/** Further than this between two snapshots nobody went, in metres: they were put there. */
const PUT = 4;

/** A creature the zone moves, as a snapshot has it. */
export interface Led {
	kind: 'timber-wolf';
	x: number;
	y: number;
	z: number;
	yaw: number;
	/** What it has left of its health, 0 to 1. */
	left: number;
	does: Does;
	/** How many things it has begun to do. */
	begun: number;
	/** How fast it goes, in metres a second. */
	pace: number;
}

/** One of the village who is hurt: what they have left, 0 to 1, and whether they are struck down, and home in bed since. */
export interface Ails {
	left: number;
	down: boolean;
	abed: boolean;
}

/** Its jaws on the player, or on one who goes with them by their number. */
export interface Bitten {
	by: number;
	who: number | null;
	harm: number;
	way: { x: number; z: number };
}

const rows = (all: ArrayLike<number>, wide: number) => Array.from({ length: Math.floor(all.length / wide) }, (_, i) => Array.from({ length: wide }, (_, k) => all[i * wide + k]));

/** The creatures of the valley, which are the same for all who share it. */
export class Herd {
	private readonly had = new Map<number, { tick: number; led: Led }[]>();
	private bites: Bitten[] = [];
	/** Those of the village who are hurt, by their places in `FOLK`; null until the zone has told of them. */
	folk: ReadonlyMap<number, Ails> | null = null;

	constructor(
		private readonly zone: Pick<Zone, 'creatures' | 'bites' | 'strike'>,
		private readonly send: (frame: Uint8Array) => void,
		private readonly hz: number,
	) {}

	/** Takes in a snapshot. */
	hear(tick: number): void {
		const there = new Set<number>();
		const folk = new Map<number, Ails>();
		for (const [id, kind, x, y, z, yaw, left, does, begun] of rows(this.zone.creatures(), FIELDS)) {
			if (kind === ZoneCreatureKind.villager) folk.set(id - FIRST, { left, down: does === DOWN || does === ABED, abed: does === ABED });
			const [of, now] = [KINDS[kind], DOES[does]];
			if (!of || !now) continue;
			there.add(id);
			const was = this.had.get(id) ?? [];
			if (was.length && tick <= was.at(-1)!.tick) continue;
			this.had.set(id, [...was, { tick, led: { kind: of, x, y, z, yaw, left, does: now, begun, pace: 0 } }].slice(-KEPT));
		}
		for (const id of this.had.keys()) if (!there.has(id)) this.had.delete(id);
		this.folk = folk;
	}

	/** Takes in what the zone tells but once. */
	bitten(): void {
		this.bites.push(...rows(this.zone.bites(), BITE).map(([by, who, harm, x, z]) => ({ by, who: who < 0 ? null : who, harm, way: { x, z } })));
	}

	clear(): void {
		this.had.clear();
		this.bites = [];
		this.folk = null;
	}

	get ids(): number[] {
		return [...this.had.keys()];
	}

	/** How one was at a moment of the zone. */
	at(id: number, tick: number): Led | null {
		const had = this.had.get(id);
		if (!had) return null;
		const next = had.findIndex((h) => h.tick > tick);
		const b = next < 0 ? had.at(-1)! : had[next];
		const a = had[(next < 0 ? had.length : next) - 1];
		const far = a ? Math.hypot(b.led.x - a.led.x, b.led.z - a.led.z) : 0;
		if (!a || a === b || far > PUT) return b.led;
		const long = b.tick - a.tick;
		const k = (tick - a.tick) / long;
		const mix = (p: number, q: number) => p + (q - p) * k;
		const round = Math.atan2(Math.sin(b.led.yaw - a.led.yaw), Math.cos(b.led.yaw - a.led.yaw));
		return { ...a.led, x: mix(a.led.x, b.led.x), y: mix(a.led.y, b.led.y), z: mix(a.led.z, b.led.z), yaw: a.led.yaw + round * k, left: b.led.left, pace: (far / long) * this.hz };
	}

	/** Tells the zone of a blow, by the player or one who goes with them. */
	strike(id: number, harm: number, shakes: boolean): void {
		this.send(this.zone.strike(id, harm, shakes));
	}

	/** Tells the zone that a foe took `share` of what one of the village has whole. */
	harm(folk: number, share: number): void {
		this.strike(FIRST + folk, share * VIGOUR, false);
	}

	/** The bites since last asked. */
	takes(): Bitten[] {
		return this.bites.splice(0);
	}
}
