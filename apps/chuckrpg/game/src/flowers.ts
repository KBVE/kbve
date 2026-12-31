import FLORA from './flora.json';

/** Where flowers and leafy plants grow and which, for the brush shader and worked out the same way on the CPU, for the flowers near by and what lands on them. */

/** A kind of plant as bake/flowers.mjs made it: how wide and high it is, with a little to spare, where its heads are, and its corners, all in millimetres, with where those are on the page in 4096ths. One that is dense is dark within; `fruit` is which of its corners are what can be picked off it. */
export const KINDS: readonly { name: string; dense?: boolean; fruit?: number[]; card: number[]; heads: number[][]; at: number[]; uv: number[]; index: number[] }[] = FLORA;
const of = (name: string) => KINDS.findIndex((k) => k.name === name);
/** How many of them are flowers, which come first, and which the others are. */
const PETALLED = of('oats');
const [OATS, FERN, BROADLEAF, NETTLE, BLUEBERRY, STRAWBERRY, SHRUB, TOADSTOOL, MUSHROOM] = ['oats', 'fern', 'broadleaf', 'nettle', 'blueberry', 'strawberry', 'shrub', 'toadstool', 'mushroom'].map(of);
/** How large the beds are that are mostly of one kind, in metres, and how many in them are of another. */
const BED = 6;
const STRAYS = 0.12;
/** The same of what grows in the shade. */
const SHADED = 4;
/** How many spots have a flower where they grow thickest, and how many anywhere else on good ground. */
const [THICK, THIN] = [0.17, 0.012];
/** How many spots have a leafy plant right under trees, how many in a thicket on open ground, how many spots in the shade have a mushroom, and how many of rank ground have oats. */
const [WOOD, THICKET, CAPS, RANK] = [0.36, 0.2, 0.02, 0.055];
/** How many leafy plants are a small bush, and how large the patches are that have bushes of one kind, in metres. */
const [BUSHY, PATCH] = [0.05, 11];
const float = (v: number) => v.toFixed(4);

/** The same for a shader: which kind grows on a spot, or -1. Wants `murk` and `chances`. */
export const bloomed = /* glsl */ `
float blooms(vec2 at) {
	return ${float(THIN)} + ${float(THICK)} * smoothstep(0.5, 0.6, murk(at + 53.0, 14.0));
}
int grown(ivec2 spot, vec2 at, vec4 more, float rank, float under) {
	bool leafy = more.z < smoothstep(0.1, 0.4, under) * ${float(WOOD)} + smoothstep(0.56, 0.66, murk(at + 71.0, 21.0)) * ${float(THICKET)};
	bool petalled = !leafy && more.z <= 0.982 && more.z > 1.0 - blooms(at) * (1.0 - under);
	if (leafy || petalled) {
		vec4 own = chances(spot, 3u);
		if (leafy && own.z < ${float(BUSHY)}) {
			float patch_ = chances(ivec2(floor(at / ${float(PATCH)})), 7u).x;
			return patch_ < 0.4 ? ${SHRUB} : patch_ < 0.75 ? ${BLUEBERRY} : ${STRAWBERRY};
		}
		float kind = own.x < ${float(STRAYS)} ? own.y : chances(ivec2(floor((at + (murk(at + 17.0, 23.0) - 0.5) * 12.0) / (leafy ? ${float(SHADED)} : ${float(BED)}))), leafy ? 6u : 5u).x;
		return leafy ? (kind < 0.5 ? ${FERN} : kind < 0.76 ? ${BROADLEAF} : ${NETTLE}) : min(${PETALLED - 1}, int(kind * ${PETALLED}.0));
	}
	if (under > 0.3 && more.w > ${float(1 - CAPS)}) return more.w > ${float(1 - CAPS * 0.4)} ? ${TOADSTOOL} : ${MUSHROOM};
	if (more.z > 0.982) return ${BROADLEAF};
	return rank > 0.5 && under < 0.3 && more.w < ${float(RANK)} ? ${OATS} : -1;
}`;

/** A picture read as the shader reads it: RGBA bytes, `side` square, rows from the bottom. */
export type Picture = { data: ArrayLike<number>; side: number };

/** The shader's `chances`: four numbers, 0 to 1, for a spot of the grid. */
export function chances(x: number, z: number, salt: number): [number, number, number, number] {
	const v = [x + 4096, z + 4096, salt, 77].map((n) => (Math.imul(n >>> 0, 1664525) + 1013904223) >>> 0);
	const mix = (v: number[]) => {
		const [x, y, z, w] = v;
		return [(x + Math.imul(y, w)) >>> 0, (y + Math.imul(z, x)) >>> 0, (z + Math.imul(x, y)) >>> 0, (w + Math.imul(y, z)) >>> 0];
	};
	const u = mix(v).map((n) => (n ^ (n >>> 16)) >>> 0);
	return mix(u).map((n) => (n >>> 8) / 16777215) as [number, number, number, number];
}

/** One channel of a picture at `uv`, filtered as the card's linear filter does, and wrapped. */
export function sample({ data, side }: Picture, u: number, v: number, channel: number, wraps = true): number {
	const [x, y] = [u * side - 0.5, v * side - 0.5];
	const [i, j] = [Math.floor(x), Math.floor(y)];
	const [fx, fy] = [x - i, y - j];
	const at = (a: number, b: number) => {
		if (wraps) [a, b] = [((a % side) + side) % side, ((b % side) + side) % side];
		else [a, b] = [Math.max(0, Math.min(side - 1, a)), Math.max(0, Math.min(side - 1, b))];
		return data[(b * side + a) * 4 + channel] / 255;
	};
	const low = at(i, j) * (1 - fx) + at(i + 1, j) * fx;
	const high = at(i, j + 1) * (1 - fx) + at(i + 1, j + 1) * fx;
	return low * (1 - fy) + high * fy;
}

const smooth = (a: number, b: number, x: number) => {
	const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
	return t * t * (3 - 2 * t);
};

/** What the shader reads to place them, and the grid. */
export type Bed = { murk: Picture; meadow: Picture; each: number; fine: number; edge: number; near: { x: number; z: number } };
/** A plant: where it stands, which kind it is, how large, and which way it is turned. */
export type Bloom = { x: number; z: number; kind: number; size: number; turn: number };
/** A flower's head: where it is, and how high above the ground. */
export type Head = { x: number; z: number; high: number };

/** How far apart those spots are, in metres. */
export const SPOT = 0.42;
/** The spots whose plant has been picked, and how often that has changed. */
export const bare = { spots: new Set<string>(), changes: 0 };
/** The side of the picture a shader finds them in, which goes round. */
export const BARED = 512;
/** What a spot of the grid goes by. */
export const spotOf = (x: number, z: number) => `${x},${z}`;
/** Marks the spots that are bare, in that picture. */
export function bared(data: Uint8Array): void {
	data.fill(0);
	for (const spot of bare.spots) {
		const [x, z] = spot.split(',').map((v) => ((Number(v) % BARED) + BARED) % BARED);
		data[z * BARED + x] = 255;
	}
}

/** What grows on a spot of the grid, or null. */
export function bloom({ murk, meadow, each, fine, edge, near }: Bed, x: number, z: number): Bloom | null {
	if (bare.spots.size && bare.spots.has(spotOf(x, z))) return null;
	const more = chances(x, z, 2);
	const own = chances(x, z, 1);
	const [ax, az] = [(x + own[0]) * each, (z + own[1]) * each];
	if (Math.max(Math.abs(ax - near.x), Math.abs(az - near.z)) > edge) return null;
	const [u, v] = [(ax - near.x + fine) / (fine * 2), (az - near.z + fine) / (fine * 2)];
	const [bad, rank, under] = [0, 1, 3].map((c) => sample(meadow, u, v, c, false));
	if (more[0] < bad * 1.1) return null;
	const noise = (off: number, size: number) => sample(murk, (ax + off) / size, (az + off) / size, 0);
	const leafy = more[2] < smooth(0.1, 0.4, under) * WOOD + smooth(0.56, 0.66, noise(71, 21)) * THICKET;
	const petalled = !leafy && more[2] <= 0.982 && more[2] > 1 - (THIN + THICK * smooth(0.5, 0.6, noise(53, 14))) * (1 - under);
	let kind = -1;
	if (leafy || petalled) {
		const strays = chances(x, z, 3);
		const off = (noise(17, 23) - 0.5) * 12;
		const bed = leafy ? SHADED : BED;
		const pick = strays[0] < STRAYS ? strays[1] : chances(Math.floor((ax + off) / bed), Math.floor((az + off) / bed), leafy ? 6 : 5)[0];
		const patch = chances(Math.floor(ax / PATCH), Math.floor(az / PATCH), 7)[0];
		if (leafy && strays[2] < BUSHY) kind = patch < 0.4 ? SHRUB : patch < 0.75 ? BLUEBERRY : STRAWBERRY;
		else kind = leafy ? (pick < 0.5 ? FERN : pick < 0.76 ? BROADLEAF : NETTLE) : Math.min(PETALLED - 1, Math.floor(pick * PETALLED));
	} else if (under > 0.3 && more[3] > 1 - CAPS) kind = more[3] > 1 - CAPS * 0.4 ? TOADSTOOL : MUSHROOM;
	else if (more[2] > 0.982) kind = BROADLEAF;
	else if (rank > 0.5 && under < 0.3 && more[3] < RANK) kind = OATS;
	if (kind < 0) return null;
	return { x: ax, z: az, kind, size: (0.8 + more[1] * 0.4) * (1 - bad * 0.6), turn: own[3] * 37 };
}

/** The flower head nearest a point within `most` metres, or null. */
export function nearest(bed: Bed, x: number, z: number, most: number): Head | null {
	const reach = Math.ceil((most + 0.6) / bed.each);
	const [cx, cz] = [Math.floor(x / bed.each), Math.floor(z / bed.each)];
	let [best, least]: [Head | null, number] = [null, most];
	for (let i = -reach; i <= reach; i++)
		for (let j = -reach; j <= reach; j++) {
			const f = bloom(bed, cx + i, cz + j);
			if (!f) continue;
			const [c, s] = [Math.cos(f.turn), Math.sin(f.turn)].map((v) => (v * f.size) / 1000);
			for (const [a, high, b] of KINDS[f.kind].heads) {
				const head = { x: f.x + a * c - b * s, z: f.z + a * s + b * c, high: (high * f.size) / 1000 };
				const far = Math.hypot(head.x - x, head.z - z);
				if (far < least) [best, least] = [head, far];
			}
		}
	return best;
}
