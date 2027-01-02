/** What client/src/web.rs is once built, by client/wasm.sh. */
export interface Zone {
	join(name: string, token: string, x: number, y: number, z: number, below: boolean, worn: string[], held: string, allies: string[]): Uint8Array;
	/** No slot is below 0. */
	plays(slot: number, page: number): void;
	deed(page: number, seq: number, kind: number, by: string, refs: string[], changes: Int32Array, skills: string[], xp: Uint32Array, from: string, to: string, heap: string, piles: string): Uint8Array;
	/** What the zone understands, by `KNOWS`: 0 until it says so. */
	knows(): number;
	vitals(health: number, energy: number, mana: number): Uint8Array;
	owns(): string[];
	part(): void;
	look(worn: string[], held: string, allies: string[]): Uint8Array;
	band(allies: Float64Array): void;
	walk(x: number, z: number, yaw: number, pitch: number, jump: boolean, does: Float64Array): Uint8Array;
	ride(x: number, y: number, z: number, yaw: number, pitch: number, does: Float64Array): Uint8Array;
	hear(frame: Uint8Array): Float64Array;
	me(): Float32Array;
	others(): Float64Array;
	changes(): number;
	members(): string[];
	corrections(): number;
	take(no: number, house: string, id: number): Uint8Array;
	put(no: number, house: string, into: number, slot: number, ref: string): Uint8Array;
	things(): string[];
	lies(): string[];
	/** `does` by `DOES` of barter.ts; `items` as `pile` has each, with semicolons between. */
	trade(does: number, player: number, items: string, table: number): Uint8Array;
	table(): string;
	gate(gate: number, swung: number): Uint8Array;
	swung(gate: number): number;
	mark(id: string, kind: number, value: number, at: Float32Array): Uint8Array;
	marks(): string[];
	creatures(): Float64Array;
	bites(): Float64Array;
	lead(names: string[], all: Float64Array): Uint8Array;
	foe_names(): string[];
	foes(): Float64Array;
	blow(foe: string, limb: number, harm: number, gone: number, x: number, z: number, dazes: number): Uint8Array;
	search(foe: string, ref: string, count: number, had: number): Uint8Array;
	fights(): string[];
	strike(creature: number, harm: number, shakes: boolean): Uint8Array;
}

/** What this page tells the zone: from 1, where the things it moves are from; from 2, bags and shelves; from 3, the ground; from 4, veins past what is baked; from 5, trade between players; from 6, what each pile is called; from 7, that who is far off is told of once a second. */
export const KNOWS = 7;

/** How many ticks a second the zone goes by. */
export const HZ = 30;

export const DEV = import.meta.env.MODE === 'development';

/** An address that may be told who the player is: their token goes there, so never in the clear but to this machine. */
export const safe = (url: string | undefined, dev: boolean): string | null => (url && /^wss:\/\/./.test(url) ? url : dev ? url || 'ws://127.0.0.1:7211/ws' : null);

/** Where the valley is shared, or null in a build that was told of nowhere. */
export const SERVER = safe(import.meta.env.VITE_PSX_ZONE, DEV);

/** A glob, as the build is not in git and the game goes without it. */
const built = import.meta.glob<{ default: () => Promise<unknown>; ZoneClient: new () => Zone }>('./wasm/psx_client.js');

/** Whether this build can share the valley at all. */
export const offers = SERVER !== null && Object.keys(built).length > 0;

let fetched: Promise<new () => Zone> | null = null;
/** Fetches what `zone` is made of, so that it is there by then. */
export const fetches = (): Promise<new () => Zone> =>
	(fetched ??= Object.values(built)[0]()
		.then(async ({ default: init, ZoneClient }) => {
			await init();
			return ZoneClient;
		})
		.catch((e) => {
			fetched = null;
			throw e;
		}));

export const zone = async (): Promise<Zone> => new (await fetches())();
