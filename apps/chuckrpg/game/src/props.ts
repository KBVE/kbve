import { CELL, type Spot, type Torch } from './dungeon';
import type { Fixture } from './fixture';
import type { Ledges } from './hollow';
import type { Lode } from './lode';
import { FRAME } from './painting';
import { HIGH } from './room';
import type { Pools } from './water';
import type { Wire } from './crypt';

export type PropKind = 'crate' | 'barrel' | 'chest' | 'pillar' | 'door' | 'wall' | 'altar' | 'vase' | 'table' | 'stool' | 'shelf' | 'jug' | 'candle' | 'bottle' | 'painting' | 'spire' | 'well' | 'coffin' | 'bunk' | 'bench' | 'slab' | 'rope' | 'taper' | 'trunk' | 'vat' | 'rack' | 'desk' | 'settle';
interface Make {
	/** Width and depth, and height, in metres; a door's width is its thickness. */
	w: number;
	h: number;
	/** Its length, where that is not its width. */
	long?: number;
	/** Blows it takes; 0 stands for ever. */
	blows: number;
}
export const PROPS: Record<PropKind, Make> = {
	/** What a clerk of the lifts has before their window, and what those who wait for one sit on. */
	desk: { w: 0.62, long: 1.9, h: 1.02, blows: 0 },
	settle: { w: 0.48, long: 1.6, h: 0.92, blows: 3 },
	crate: { w: 0.8, h: 0.8, blows: 3 },
	barrel: { w: 0.6, h: 0.9, blows: 2 },
	chest: { w: 0.7, h: 0.5, blows: 3 },
	pillar: { w: 0.8, h: HIGH, blows: 0 },
	door: { w: 0.16, long: CELL, h: HIGH, blows: 4 },
	/** Cracked, and as deep as what it fills. */
	wall: { w: CELL, h: HIGH, blows: 4 },
	altar: { w: 0.8, h: 0.95, blows: 0 },
	vase: { w: 0.46, h: 0.72, blows: 1 },
	table: { w: 0.75, long: 1.5, h: 0.78, blows: 2 },
	stool: { w: 0.36, h: 0.46, blows: 1 },
	shelf: { w: 0.34, long: 1.3, h: 2.05, blows: 3 },
	jug: { w: 0.18, h: 0.24, blows: 1 },
	candle: { w: 0.14, h: 0.24, blows: 1 },
	bottle: { w: 0.1, h: 0.25, blows: 1 },
	painting: { w: FRAME.deep, long: FRAME.w, h: FRAME.h, blows: 1 },
	/** Rock that has grown from a cave's floor. */
	spire: { w: 0.5, h: 1.3, blows: 0 },
	well: { w: 1.3, h: 0.84, blows: 0 },
	taper: { w: 0.6, h: 2.1, blows: 0 },
	/** The same, the size of a tree. */
	trunk: { w: 1, h: 3.5, blows: 0 },
	vat: { w: 1.1, h: 0.82, blows: 0 },
	rack: { w: 0.4, long: 1.3, h: 1.7, blows: 2 },
	/** Stood on its end. */
	coffin: { w: 0.42, long: 0.77, h: 2, blows: 3 },
	/** Two beds, one over the other. */
	bunk: { w: 0.85, long: 1.95, h: 1.72, blows: 3 },
	bench: { w: 0.4, long: 1.4, h: 0.46, blows: 2 },
	/** Where the dead were washed. */
	slab: { w: 0.8, long: 1.9, h: 0.86, blows: 0 },
	rope: { w: 0.44, h: 0.19, blows: 1 },
};

/** How high a fire hangs under a high ceiling, and how wide its bowl is, in metres. */
export const BOWL = { y: 3.05, r: 0.5 };

export interface Prop extends Spot {
	/** The same every time its block is made. */
	id: string;
	kind: PropKind;
	/** For a door or a wall, whether it stands across the way along x rather than z; for a table or a shelf, whether it is long along z. */
	turned?: boolean;
	/** Whether it holds more than others of its kind. */
	rich?: boolean;
	/** The prop it stands on, or `wall` if it hangs there, and how high that is. */
	on?: string;
	/** Which of its kind it is, where they are not alike. */
	which?: number;
	y?: number;
	/** Whether it is a door of the valley, and in no block. */
	gate?: boolean;
}

/** How wide and deep a prop stands. */
export function girth({ kind, turned }: Prop): [number, number] {
	const { w, long = w } = PROPS[kind];
	return turned ? [w, long] : [long, w];
}

/** A torch, or the fire on an altar, by its id. */
export type Flame = Torch & { id: string; altar?: string };

/** All the bones of a skeleton, in a heap whose skull looks `turn` way. A `trap` gets up, and a `guard` when the beast of its hall does. */
export interface Heap extends Spot {
	id: string;
	turn: number;
	/** Which of the ways heaps lie. */
	which: number;
	trap: boolean;
	guard?: boolean;
}

/** What lies flat on the floor or hangs out of reach, and is in nobody's way. A rug is long along z before its turn. */
export interface Flat extends Spot {
	kind: 'rug' | 'drain' | 'hook';
	turn: number;
}

/** An arch over a road, by the middle of it; a `turned` one goes over a road along x. */
export interface Arch extends Spot {
	turned: boolean;
}

export interface Block {
	open: Uint8Array;
	/** The cells with a ceiling as high as a great hall's. */
	tall: Uint8Array;
	arches: Arch[];
	/** The coffin a necromancer lies in, by its id, if one does. */
	tomb?: string;
	/** The lines of name tags strung across its rooms, in a crypt. */
	wires?: Wire[];
	/** Where its road begins, if it has one, and the way along it from there. */
	head?: Spot & { yaw: number };
	torches: (Omit<Flame, 'id'> & { id?: string })[];
	props: Prop[];
	fixtures?: Fixture[];
	flats?: Flat[];
	foes: Spot[];
	heaps: Heap[];
	/** The middles of its modules that have floor, in metres. */
	floor: Spot[];
	/** How high the floor is, where it is a cavern. */
	ledges?: Ledges;
	/** The water that stands in it, in a cave. */
	pools?: Pools;
	/** The ore in its walls, in a cave. */
	veins?: Lode[];
	/** The floor of its great hall, where something old lies, if it has one. */
	hall?: Hall;
}

/** A room without a thing standing in it, by its low and high corners, in metres. */
export interface Hall {
	id: string;
	lo: Spot;
	hi: Spot;
	/** Where what it has eaten lies, by the walls. */
	nests: Spot[];
}

/** A doorway's jambs, and how high it is. */
export const JAMB = 0.2;
export const LINTEL = 2.5;
export const LEAF = CELL / 2 - JAMB;
/** A leaf's thickness, and how deep its frame is. */
export const THICK = 0.09;
export const DEEP = 0.4;

/** Where on a table its jug stands, in the table's own axes. */
export const JUG = { x: -0.42, z: -0.12 };
/** The same for the candles on whatever has them, and how high each stands. A shelf's is in among its books. */
export const CANDLES: Partial<Record<PropKind, { x: number; y: number; z: number }[]>> = {
	table: [{ x: 0.48, y: PROPS.table.h, z: -0.1 }],
	shelf: [{ x: 0.26, y: 1.08, z: 0 }],
	altar: [-0.29, 0.29].map((x) => ({ x, y: PROPS.altar.h, z: 0 })),
};

/** Where bottles may stand, as `CANDLES` has candles. */
export const DRINKS: Partial<Record<PropKind, { x: number; y: number; z: number }[]>> = {
	table: [{ x: -0.2, y: PROPS.table.h, z: -0.2 }, { x: 0.24, y: PROPS.table.h, z: -0.22 }, { x: -0.6, y: PROPS.table.h, z: 0.14 }],
	shelf: [{ x: -0.34, y: 1.56, z: 0.04 }, { x: -0.2, y: 0.6, z: 0.04 }],
	crate: [{ x: 0.17, y: PROPS.crate.h, z: -0.14 }, { x: -0.2, y: PROPS.crate.h, z: 0.12 }],
};

/** Where in the level a place on a prop is. */
export function set(p: Prop, { x, z }: Spot, turned = p.turned): Spot {
	const side = p.kind === 'shelf' ? fronts(p) : 1;
	return { x: p.x + (turned ? z : x) * side, z: p.z + (turned ? -x : z) * side };
}

/** Whether a kind has a front, which is out into the room. */
export const faced = (kind: PropKind): boolean => kind === 'desk' || kind === 'settle' || kind === 'shelf' || kind === 'painting' || kind === 'coffin' || kind === 'bunk' || kind === 'bench';

/** Whether a shelf's, a coffin's or a painting's own +z or the other way is out into the room. */
export function fronts(p: Prop): number {
	const v = p.turned ? p.x : p.z;
	return Math.sign((Math.floor(v / CELL) + 0.5) * CELL - v) || 1;
}
