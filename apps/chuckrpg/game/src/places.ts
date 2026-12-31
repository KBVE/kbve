import type { Spot } from './dungeon';
import { DENS } from './den';
import { TOPS } from './ranges';
import { PEAKS } from './relief';
import type { Sign } from './signs';
import { ALTAR, BARROWS, HAMLET, OUTCROPS, TARN, TOLL, road, type House } from './valley';
import { GREENS } from './villages';
import type { Word } from './words';

/** Somewhere in the valley that the map and the compass show. */
export interface Place extends Spot {
	id: string;
	sign: Sign;
	name?: Word;
	/** From how far off the compass shows it, in metres, if it does. */
	far?: number;
	/** How near the player must have been for it to be known, in metres; without it, it always is. */
	finds?: number;
	/** Whether it is seen from so far off that nobody is told it was found. */
	plain?: boolean;
	/** From how many pixels to a metre on the map shows it, and up to how many. */
	from?: number;
	to?: number;
}
/** How many pixels a metre is where the village's houses can be told apart, and where all of the valley is a hand wide. */
const APART = 1.5;
const SMALL = 0.55;
export const legible = ({ from = 0, to = Infinity }: Place, zoom: number): boolean => zoom >= from && zoom < to;

/** How far along the road the pass and the second valley are. */
const [OVER, BEYOND] = [-300, -570];

const middle = (of: typeof HAMLET): Spot => of.reduce((a, { block: b }) => ({ x: a.x + b.x / of.length, z: a.z + b.z / of.length }), { x: 0, z: 0 });
const [village, farm] = [middle(HAMLET.filter((h) => h.z > OVER)), middle(HAMLET.slice(12, 15))];
const house = (of: House): Spot => {
	const { block } = HAMLET.find((h) => h.house === of)!;
	return { x: block.x, z: block.z };
};

/** What those mountains are called that have a name. */
const NAMED: Record<string, Word> = { horn: 'chart.horn', sisters: 'chart.sisters', anvil: 'chart.anvil', saddle: 'chart.saddle', tusk: 'chart.tusk', watcher: 'chart.watcher', gate: 'chart.gate' };
/** How far off those are that are only there to be looked at, in metres. */
const FAR = 1050;
/** From how far off a mountain is known for what it is, in metres. */
const LOOMS = 640;

/** In the order their names are put on the map: where two would lie over each other the first is kept. */
export const PLACES: readonly Place[] = [
	{ id: 'village', sign: 'village', name: 'chart.village', far: 500, to: APART, ...village },
	...BARROWS.map((b, i): Place => ({ id: `barrow ${i}`, sign: 'barrow', name: 'chart.barrow', far: 400, x: b.x, z: b.z })),
	{ id: 'altar', sign: 'altar', name: 'chart.altar', far: 150, from: SMALL, x: ALTAR.x, z: ALTAR.z },
	{ id: 'toll', sign: 'toll', name: 'chart.toll', far: 200, from: SMALL, x: TOLL.x, z: TOLL.z },
	...DENS.map(({ x, z }, i): Place => ({ id: i ? `den ${i}` : 'den', sign: 'den', name: 'chart.den', far: 150, finds: 35, x, z })),
	// The first green is the middle of the village above.
	...GREENS.slice(1).map(({ ref, x, z }): Place => ({ id: ref, sign: 'village', name: `chart.${ref}` as Word, far: 300, finds: 70, x, z })),
	{ id: 'farm', sign: 'farm', name: 'chart.farm', far: 200, finds: 70, ...farm },
	{ id: 'tarn', sign: 'tarn', name: 'chart.tarn', far: 200, finds: 60, x: TARN.x, z: TARN.z },
	{ id: 'pass', sign: 'pass', name: 'chart.pass', far: 500, finds: 170, x: road(OVER), z: OVER },
	{ id: 'vale', sign: 'vale', name: 'chart.vale', far: 400, finds: 170, x: road(BEYOND), z: BEYOND },
	...PEAKS.filter(({ x, z }) => Math.max(Math.abs(x), Math.abs(z)) < FAR).map(({ id }): Place => ({ id: `peak ${id}`, sign: 'peak', name: NAMED[id], finds: LOOMS, plain: true, x: TOPS[id][0], z: TOPS[id][1] })),
	{ id: 'inn', sign: 'inn', name: 'chart.inn', from: APART, ...house('inn') },
	{ id: 'smithy', sign: 'smithy', name: 'chart.smithy', from: APART, ...house('blacksmith_a') },
	{ id: 'longhouse', sign: 'longhouse', name: 'chart.longhouse', from: SMALL, ...house('viking_longhouse_a') },
	...OUTCROPS.map((o, i): Place => ({ id: `vein ${i}`, sign: 'ore', finds: 12, from: 1.1, x: o.x, z: o.z })),
];

export const known = (p: Place, found: ReadonlySet<string>): boolean => !p.finds || found.has(p.id);

/** Those that are found from where the player stands and were not before. */
export const finds = (at: Spot, found: ReadonlySet<string>): Place[] => PLACES.filter((p) => p.finds && !found.has(p.id) && Math.hypot(p.x - at.x, p.z - at.z) < p.finds);
