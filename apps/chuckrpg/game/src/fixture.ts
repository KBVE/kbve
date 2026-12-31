import { CELL, type Spot } from './dungeon';
import { AROUND } from './modules';
import { DEEP } from './props';
import { Vector3 } from 'three';

/** Something built into the dungeon that can be worked. */
export interface Fixture extends Spot {
	/** `bx,bz,f:name`, where the name says what it is for and not where it comes in a list. */
	id: string;
	kind: 'gate' | 'lever' | 'winch';
	/** Which of `AROUND` it faces: for a gate, the side its bolt is on; a lever or a winch stands at the foot of the wall behind it. */
	faces: 0 | 1 | 2 | 3;
	/** How wide and high a gate's opening is, in metres. */
	w?: number;
	h?: number;
	/** Whether a gate is let go by hand, from the side it faces, and is open from then on. */
	bolted?: boolean;
	/** The ids of what it works. */
	works?: string[];
	/** Whether it is of boards that nobody sees through, and is drawn and moved by what it belongs to. */
	solid?: boolean;
	/** What working it is called, if not by what it is. */
	says?: () => string;
	/** Where the chain to what it works turns, if it does not go along the wall and then straight there. */
	chain?: Spot[];
}

/** How thick a gate's bars are with what holds them, and how far of its height it stays in view when it is up, in metres. */
export const IRON = 0.1;
export const SHOWS = 0.12;
/** How far from its wall the chain of a lever runs, and of a winch. */
export const CHAINS = [0.12, 0.33];
/** How high a gate has to be for anyone to go under it, in metres. */
const UNDER = 1.9;

export interface Slab {
	lo: Vector3;
	hi: Vector3;
}

export const sized = ({ w = CELL, h = 2.5 }: Fixture) => ({ w, h });
/** The way a fixture faces. */
export const out = ({ faces }: Fixture) => new Vector3(AROUND[faces][0], 0, AROUND[faces][1]);
/** How far in front of a fixture someone is, in metres; behind it is less than 0. */
export const before = (f: Fixture, at: Spot) => (at.x - f.x) * AROUND[f.faces][0] + (at.z - f.z) * AROUND[f.faces][1];
/** How far round a fixture turns from facing +z, in radians. */
export const heading = ({ faces }: Fixture) => Math.atan2(AROUND[faces][0], AROUND[faces][1]);

/** How high chains run, how wide and deep a winch stands, and how high it is, in metres. */
export const RUNS = 2.95;
export const WINCH = { w: 1, d: 0.62, h: 1.5 };

/** The corners a chain goes by, from the fixture to what it works, on the plan. */
export function route(f: Fixture, to: Fixture): Spot[] {
	const start = { x: f.x + out(f).x * CHAINS[f.kind === 'winch' ? 1 : 0], z: f.z + out(f).z * CHAINS[f.kind === 'winch' ? 1 : 0] };
	if (f.chain) return [start, ...f.chain, { x: to.x, z: to.z }];
	const turn = f.faces % 2 ? { x: start.x, z: to.z } : { x: to.x, z: start.z };
	// Along the wall it may come to the stone over a gate, and goes in there.
	const across = f.faces % 2 !== to.faces % 2;
	return across ? [start, turn] : [start, turn, { x: to.x, z: to.z }];
}

/** What of a fixture always stands in the way, whatever has been done to it: the stone about a gate is for `surround`. */
export function stands(f: Fixture): Slab | null {
	if (f.kind !== 'winch') return null;
	const o = out(f).multiplyScalar(WINCH.d / 2);
	return across({ ...f, x: f.x + o.x, z: f.z + o.z }, 0, 0, WINCH.w, WINCH.h, WINCH.d);
}

/** A box across a gate's way, `along` it from the middle and up from `y`. */
function across(f: Fixture, along: number, y: number, w: number, h: number, d: number): Slab {
	const turned = f.faces % 2 === 1;
	const [x, z, dx, dz] = turned ? [f.x, f.z + along, d / 2, w / 2] : [f.x + along, f.z, w / 2, d / 2];
	return { lo: new Vector3(x - dx, y, z - dz), hi: new Vector3(x + dx, y + h, z + dz) };
}

/** The bars of a gate that is so far `up`, 0 to 1. */
export function bars(f: Fixture, up: number): Slab {
	const { w, h } = sized(f);
	return across(f, 0, up * (h - SHOWS), w, h, IRON);
}

/** The stone over a gate, and beside one that is narrower than its cell, under a ceiling as high as `top`. */
export function surround(f: Fixture, top: number): Slab[] {
	const { w, h } = sized(f);
	const side = (CELL - w) / 2;
	const jambs = side > 0.01 ? [-1, 1].map((end) => across(f, (end * (w + side)) / 2, 0, side, h, DEEP)) : [];
	return [across(f, 0, h, CELL, top - h, DEEP), ...jambs];
}

/** Whether a gate so far `up` is in the way of those who walk. */
export const blocks = (f: Fixture, up: number): boolean => up * (sized(f).h - SHOWS) < UNDER;
