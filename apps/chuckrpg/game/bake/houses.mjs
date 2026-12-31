// The Moore RPG template's houses, each put together from its kit pieces as the template places them, as one draw on
// one small page of pictures. Run with the folder bake/moore.py writes to.
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { Document, NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS, EXTTextureWebP } from '@gltf-transform/extensions';
import { meshopt, prune, simplifyPrimitive, weld } from '@gltf-transform/functions';
import { MeshoptEncoder, MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';
import { jambs } from './jambs.mjs';
import { relieve } from './relief.mjs';
import { Box3, Matrix3, Matrix4, Quaternion, Vector3 } from 'three';
import { grow, leaved, random } from '../src/ivy.ts';
import { TEXEL } from '../src/leafage.ts';

const here = import.meta.dirname;
const FROM = process.argv[2];
const OUT = process.argv[3] ?? join(here, '../public/models/houses');
/** What each stands on, for the game to know before it is loaded. */
const PLANS = join(here, '../src/houses.json');
/** Each leaf that shuts a doorway of a house, and so is left out of it, as the template hangs it: which kind, its hinge, which way it lies from there, whether it is mirrored, and how much wider and higher than its model. */
const LEAVES = join(here, '../src/leaves.json');
/** What bake/gaps.mjs found of the houses as they were made before: of a new one, bake both twice. */
const GAPS = join(here, '../src/gaps.json');
/** Whose walls keep what reaches into their doorways, as nobody is stopped by it. */
const CLEAR = ['inn'];
/** How far from the side of a doorway the hinge of a leaf that stands open in it may be, in metres. */
const AJAR = 0.45;
/** The windows of each. */
const WINDOWS = join(here, '../src/windows.json');
/** The boards in them, as boxes: the middle and half the size of each. bake/shutters.mjs finds them in the models. */
const SHUTS = join(here, 'shuts.json');
/** What shuts a window, and what holds that; how near each other two leaves are that shut one, and by how much their tops and sills may differ, in metres. */
const SHUTTER = /^(?!.*Door).*(Shutter(?!_Bar)|Window_Pane)/;
const HOLDS = /Shutter_Bar|Latch_Receiver|Grill/;
const PAIRED = { apart: 0.15, higher: 0.06 };
/** Where each keeps what is stood on in it, fetched with it. */
const STANDS = join(here, '../src/stands');
/** Where the ivy on each is, drawn apart from it. */
const CLIMBS = join(here, '../src/climbs');
/** Where pieces that stand alone, at their true size on the ground at their middle, are written. */
const PROPS = join(OUT, '../props');
const ONLY = process.argv[4]?.split(',');
/** The side of each picture, in texels, and how many colours it keeps. */
const SIDE = 64;
const COLOURS = 32;
/** How many texels to a metre a picture of the house itself has at least, as far as `most` a side gives it; what covers less than `least` square metres is not worth more than `small` a side. */
const NEAR = { texels: 100, most: 256, small: 128, least: 4 };
/** The daub, whose one picture spans a panel or more, kept finer than the rest, and made as the template's material makes it: its face in its tint, with the mud run down it where its grunge is, so far. */
const DAUB = { side: 256, colours: 64, dirt: 0.55 };
/** What is within a house rather than of it. */
const INSIDE = /Bed|Pillow|Mattress|Blanket|Chest|Broom|Quilt|Bucket|Candle|Barrel|Basket|Stool|Table|Chair|Bench|Shelf|Cabinet|Drawers|Book|Rug|Tapestry|Firewood|Cooking|Hearth|Anvil|Forge|Fork|Chisel|Hammer|Tongs|Punch|Shield|Sword|Mace|Axe|Spear|Helmet|Bracers|Breastplate|Gauntlets|Spaulders|Great_Helm|Cup|Bowl|Plate|Jug|Bottle|Apple|Pear|Cabbage|Carrot|Herring|Chicken|Coin|Pot\b|Pan\b|Knife|Spoon|Straw|Mug|Lantern|Chandelier|Candelabra|Display|Sack|Crate|Keg|Tankard|Loaf|Cheese|Meat|Fish|Ham|Pie|Bread|Dish|Tray|Pitcher|Goblet|Lamp/;
/** Which of that is furnished with the dungeon's like of it, as src/household.ts makes them, by the template's piece; the rest is left out. */
const HOMELY = [
	['bed', /Single_Bed_A$|King_Size_Bed_A$|Kingsize_Bed_A$|Poster_Bed_A$/],
	['shelf', /Shelf_[AB]$|Bookshelf_[AB]$|MH_Cabinet$/],
	['chest', /Chest_Base_[AB]\d?$|Chest_Of_Drawers/],
	['table', /Table_A$/],
	['bench', /Bench_A$/],
	['stool', /Chair(_[AB])?$|Stool_A$/],
	['barrel', /Barrel_[AB]$/],
	['jug', /Jug_A$/],
	['rug', /Rug_A/],
];
const homely = (mesh) => HOMELY.find(([, test]) => test.test(mesh.split('.').pop()))?.[0];
/** What else of that is set within as the template has it, arms and armour left to be found: how small a thing may be, across, in metres; how many triangles all of it keeps, and how far that may move it, as a share of its size; and its pictures at a leaf's texel, no fewer and no more texels a side than these. */
const WIELDED = /Shield|Sword|Mace|War_Axe|Spear|Helmet|Bracers|Breastplate|Gauntlets|Spaulders|Great_Helm|Display|Rack/;
const TRIFLE = 0.08;
const FURNISHED = 9000;
const FINE = { rough: 0, least: 128, most: 256, across: 900, fewest: 120, error: 0.01 };
/** What fills a window. */
const PANE = /Shutter_[A-Z]$|Grill|Window_Pane|Stone_Window/;
/** What within hangs where it is, rather than stands on anything; and what of the dungeon's a thing set on goes with, the rest having their own. */
const HANGS = /Lantern|Chandelier|Tapestry|Roast_Chicken/;
/** What is part of a piece the dungeon has its like of, or of its bedding, and goes with the piece. */
/** How long, in metres, what is held in the hand or set on a table is at most: the template's are near twice that, beside its tables. */
const TRUE_SIZE = [
	[/Apple/, 0.08],
	[/Pear/, 0.1],
	[/Cabbage/, 0.2],
	[/Carrot/, 0.3],
	[/Herring/, 0.25],
	[/Bottle/, 0.3],
	[/Cup_[AB]/, 0.12],
	[/Pint_Mug/, 0.15],
	[/Plate_A/, 0.26],
	[/Plate_B/, 0.2],
	[/Bowl_A/, 0.22],
	[/Bowl_B/, 0.16],
	[/Fork_A$/, 0.2],
	[/Spoon/, 0.18],
	[/Knife/, 0.25],
	[/Bucket/, 0.4],
];
const PART = /Chest_(Lid|Latch)|Cabinet_\w*Door|Drawer_?A$|Spigot|Mattress|Pillow|Blanket|Quilt/;
const CARRIES = /^(table|bench|stool|chest|barrel|shelf)$/;
/** What turns its front, +z, to the room, and what its head, -x, to the wall. */
const FACED = /^(shelf|bench)$/;
/** How far simplifying a house may move its surface, as a share of its size. */
const ROUGHEST = 0.004;
/** And never further than this, in metres, however large the house: a beam is a hand across. */
const TRUE = 0.01;
/** What is fitted to a wall rather than part of one, and how near a wall it has to be, in metres. */
const FITTED = /Shutter|Grill|Latch|Bar_A|Knocker/;
/** Its doors' leaves, which are left open; the steps up to them and the earth of its floors, kept only within it; and what is under it or about it, which the stone it stands on and the valley fill. */
const LEAF = /Door_Outer/;
const STEPS = /Steps_[A-Z]|SM_Plane_/;
const DOORWAY = /Doorway|Door_Way/;
const UNDER = /Undercroft|Steps_B\b|Ground_Plane|Water_Circle/;
const CLOSE = 0.5;
/** How much larger than the template's each is built, for doorways a body goes through with room. */
const SCALE = 1.2;
/** How many triangles a building may keep, the largest included. */
const BUDGET = 12000;

const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.encoder': MeshoptEncoder });
const { houses, materials } = JSON.parse(readFileSync(join(FROM, 'houses.json')));
const pieces = new Map();
const plans = existsSync(PLANS) ? JSON.parse(readFileSync(PLANS)) : {};
const gaps = existsSync(GAPS) ? JSON.parse(readFileSync(GAPS)) : {};
await MeshoptEncoder.ready;
await MeshoptSimplifier.ready;
async function piece(path) {
	const name = path.split('.').pop();
	if (!pieces.has(name)) {
		const doc = await io.read(join(FROM, 'meshes', `${name}.glb`));
		pieces.set(
			name,
			doc
				.getRoot()
				.listMeshes()
				.flatMap((m) => m.listPrimitives())
				.map((p) => lighter({ position: p.getAttribute('POSITION').getArray(), normal: p.getAttribute('NORMAL')?.getArray(), uv: p.getAttribute('TEXCOORD_0')?.getArray(), index: p.getIndices()?.getArray() })),
		);
	}
	return pieces.get(name);
}

/** What is within a house, each piece cut down to so many triangles a metre across it, no fewer than the least, as near its shape as that lets it keep. */
const ACROSS = 150;
const LEAST = 16;
const trimmed = new Map();
async function good(path, across = ACROSS, least = LEAST, error = 0.08) {
	const name = `${path.split('.').pop()}@${across}`;
	if (!trimmed.has(name))
		trimmed.set(
			name,
			(await piece(path)).map((prim) => {
				const box = new Box3().setFromArray(prim.position);
				const want = Math.max(least, Math.round(box.getSize(new Vector3()).length() * across));
				if (prim.index.length / 3 <= want) return prim;
				const position = Float32Array.from(prim.position);
				let [cut] = MeshoptSimplifier.simplify(prim.index, position, 3, want * 3, error, []);
				// A stand-in for the dungeon's piece need only keep its box; a thing drawn keeps its shape however many it takes.
				if (across === ACROSS && cut.length / 3 > want * 1.5) cut = MeshoptSimplifier.simplifySloppy(prim.index, position, 3, null, want * 3, 1)[0];
				return kept(prim, cut);
			}),
		);
	return trimmed.get(name);
}

/** A number for a thing that stays its own however the rest of what is within is sorted: from its piece and where it stands. */
const numbered = (what) => {
	let n = 0x811c9dc5;
	for (const c of what) n = Math.imul(n ^ c.charCodeAt(0), 0x01000193);
	return n >>> 0;
};
/** A small thing within a house, cut no further than keeps its shape. */
const small = (path) => good(path, FINE.across, FINE.fewest, FINE.error);

/** A piece past this many triangles is cut down on its own, as far as it keeps its shape to within ROUGH of its size. */
const PIECE = 600;
const ROUGH = 0.004;
function lighter(prim) {
	const count = prim.position.length / 3;
	const index = prim.index ? Uint32Array.from(prim.index) : Uint32Array.from({ length: count }, (_, i) => i);
	if (index.length / 3 <= PIECE) return { ...prim, index };
	let cut = index;
	for (const part of [12, 6, 3]) {
		const [less, error] = MeshoptSimplifier.simplify(index, Float32Array.from(prim.position), 3, Math.max(PIECE, Math.round(index.length / part)) * 3, ROUGH, []);
		if (error <= ROUGH) {
			cut = less;
			break;
		}
	}
	return kept(prim, cut);
}

/** `prim` with only the corners its `cut` triangles use. */
function kept(prim, cut) {
	const map = new Map();
	const out = { position: [], normal: prim.normal ? [] : undefined, uv: prim.uv ? [] : undefined, index: new Uint32Array(cut.length) };
	cut.forEach((v, i) => {
		if (!map.has(v)) {
			map.set(v, map.size);
			out.position.push(...prim.position.slice(v * 3, v * 3 + 3));
			out.normal?.push(...prim.normal.slice(v * 3, v * 3 + 3));
			out.uv?.push(...prim.uv.slice(v * 2, v * 2 + 2));
		}
		out.index[i] = map.get(v);
	});
	return out;
}

/** How fine the plan of its walls is, in metres, and between what heights over its floor a wall stands in the way. */
const CELL = 0.2;
const BAND = [0.2, 1.2];
/** How many cells wide a gap in its walls may be and still be shut, for what is within to be inside: a doorway, not a yard. */
const SHUT = 12;
/** Its walls between knee and chest: the boxes `[x, z, w, d]` that cover them and all they shut in, whether a place is within them, and whether it is in one. */
function footprint(by) {
	const all = [...by].filter(([key]) => !/Ground|Plane/.test(key)).map(([, g]) => g);
	let [x0, z0, x1, z1] = [Infinity, Infinity, -Infinity, -Infinity];
	const hits = [];
	const [a, b, c, p] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	for (const { position, index } of all)
		for (let t = 0; t < index.length; t += 3) {
			a.fromArray(position, index[t] * 3);
			b.fromArray(position, index[t + 1] * 3);
			c.fromArray(position, index[t + 2] * 3);
			if (Math.max(a.y, b.y, c.y) < BAND[0] || Math.min(a.y, b.y, c.y) > BAND[1]) continue;
			const n = Math.ceil(Math.max(a.distanceTo(b), b.distanceTo(c), c.distanceTo(a)) / (CELL / 3)) + 1;
			for (let i = 0; i <= n; i++)
				for (let j = 0; j <= n - i; j++) {
					p.copy(a).multiplyScalar(1 - (i + j) / n).addScaledVector(b, i / n).addScaledVector(c, j / n);
					if (p.y < BAND[0] || p.y > BAND[1]) continue;
					hits.push(p.x, p.z);
					[x0, z0, x1, z1] = [Math.min(x0, p.x), Math.min(z0, p.z), Math.max(x1, p.x), Math.max(z1, p.z)];
				}
		}
	const edge = SHUT + 2;
	const [nx, nz] = [Math.ceil((x1 - x0) / CELL) + edge * 2, Math.ceil((z1 - z0) / CELL) + edge * 2];
	const [ox, oz] = [x0 - edge * CELL, z0 - edge * CELL];
	const wall = new Uint8Array(nx * nz);
	for (let k = 0; k < hits.length; k += 2) wall[Math.floor((hits[k + 1] - oz) / CELL) * nx + Math.floor((hits[k] - ox) / CELL)] = 1;
	const grow = (from, r, every) => {
		const to = new Uint8Array(nx * nz);
		for (let j = 0; j < nz; j++)
			for (let i = 0; i < nx; i++) {
				let hit = every;
				for (let v = Math.max(0, j - r); v <= Math.min(nz - 1, j + r) && hit === every; v++) for (let u = Math.max(0, i - r); u <= Math.min(nx - 1, i + r); u++) if (!!from[v * nx + u] !== every) { hit = !every; break; }
				to[j * nx + i] = +hit;
			}
		return to;
	};
	// Whatever the outside cannot reach once the doorways are shut is inside, as far as the walls.
	const shut = grow(wall, Math.ceil(SHUT / 2), false);
	const out = new Uint8Array(nx * nz);
	const go = [0];
	out[0] = 1;
	while (go.length) {
		const k = go.pop();
		const [i, j] = [k % nx, Math.floor(k / nx)];
		for (const [di, dj] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
			const [u, v] = [i + di, j + dj];
			const q = v * nx + u;
			if (u < 0 || v < 0 || u >= nx || v >= nz || out[q] || shut[q]) continue;
			out[q] = 1;
			go.push(q);
		}
	}
	const full = Uint8Array.from(grow(out.map((o) => +!o), Math.ceil(SHUT / 2), true), (f, k) => f | wall[k]);
	const inside = (x, z) => {
		const [i, j] = [Math.floor((x - ox) / CELL), Math.floor((z - oz) / CELL)];
		return i >= 0 && j >= 0 && i < nx && j < nz && !!full[j * nx + i];
	};
	const walled = (x, z) => {
		const [i, j] = [Math.floor((x - ox) / CELL), Math.floor((z - oz) / CELL)];
		return i >= 0 && j >= 0 && i < nx && j < nz && !!wall[j * nx + i];
	};
	/** What the outside reaches with these places shut, round the walls as they stand. */
	const reached = (shut) => {
		const stop = Uint8Array.from(wall);
		for (const [x, z] of shut) {
			const [i, j] = [Math.floor((x - ox) / CELL), Math.floor((z - oz) / CELL)];
			if (i >= 0 && j >= 0 && i < nx && j < nz) stop[j * nx + i] = 1;
		}
		const out = new Uint8Array(nx * nz);
		const go = [0];
		out[0] = 1;
		while (go.length) {
			const k = go.pop();
			const [i, j] = [k % nx, Math.floor(k / nx)];
			for (const [di, dj] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
				const [u, v] = [i + di, j + dj];
				const q = v * nx + u;
				if (u < 0 || v < 0 || u >= nx || v >= nz || out[q] || stop[q]) continue;
				out[q] = 1;
				go.push(q);
			}
		}
		return (x, z) => {
			const [i, j] = [Math.floor((x - ox) / CELL), Math.floor((z - oz) / CELL)];
			return i < 0 || j < 0 || i >= nx || j >= nz || !!out[j * nx + i];
		};
	};
	const boxed = (grid) => merged(grid, nx, nz).map(([i, j, w, d]) => [ox + (i + w / 2) * CELL, oz + (j + d / 2) * CELL, w * CELL, d * CELL]);
	return { boxes: boxed(full), walls: boxed(wall), inside, walled, reached };
}

/** How fine what is stood on is kept, in metres, and between what heights over the floor. */
const GRAIN = 0.25;
const STOOD = [-3, 13];
/** How near two surfaces in one square are taken for one, in metres. */
const ONE = 0.15;
/** How high a step is gone up, and how much room over the feet is wanted, in metres. */
const CLIMB = 0.45;
const BODY = 1.7;
/** How much room over a surface it is kept for, in metres. */
const ROOM = 1;
/** The faces that look up over each square of its plan, each a surface of its own, lowest first. */
function stand(by, x0, z0, nx, nz) {
	const cells = Array.from({ length: nx * nz }, () => []);
	const [a, b, c, p, n] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	for (const { position, index } of by.values())
		for (let t = 0; t < index.length; t += 3) {
			a.fromArray(position, index[t] * 3);
			b.fromArray(position, index[t + 1] * 3);
			c.fromArray(position, index[t + 2] * 3);
			n.subVectors(b, a).cross(p.subVectors(c, a));
			if (Math.abs(n.y) < 0.6 * n.length() || Math.min(a.y, b.y, c.y) < STOOD[0] || Math.max(a.y, b.y, c.y) > STOOD[1]) continue;
			const k = Math.ceil(Math.max(a.distanceTo(b), b.distanceTo(c), c.distanceTo(a)) / (GRAIN / 3)) + 1;
			for (let i = 0; i <= k; i++)
				for (let j = 0; j <= k - i; j++) {
					p.copy(a).multiplyScalar(1 - (i + j) / k).addScaledVector(b, i / k).addScaledVector(c, j / k);
					const [u, v] = [Math.floor((p.x - x0) / GRAIN), Math.floor((p.z - z0) / GRAIN)];
					if (u < 0 || v < 0 || u >= nx || v >= nz) continue;
					const all = cells[v * nx + u];
					const one = all.find((g) => p.y > g[0] - ONE && p.y < g[1] + ONE);
					if (one) [one[0], one[1]] = [Math.min(one[0], p.y), Math.max(one[1], p.y)];
					else all.push([p.y, p.y]);
				}
		}
	return cells.map((all) => {
		// Those that grew into each other are one.
		const kept = [];
		for (const g of all.sort((p, q) => p[0] - q[0]))
			if (kept.length && g[0] < kept.at(-1)[1] + ONE) kept.at(-1)[1] = Math.max(kept.at(-1)[1], g[1]);
			else kept.push([...g]);
		return kept.map((g) => g[1]);
	});
}
/** Those that can be stood on: with room over them, or the next step under another. */
const standing = (tops) => tops.map((all) => all.filter((h, i) => i === all.length - 1 || all[i + 1] - h >= ROOM || all[i + 1] - h <= CLIMB));
/** The highest surface of each square up to `most`. */
const upto = (tops, most) => Float32Array.from(tops, (all) => Math.max(-Infinity, ...all.filter((h) => h <= most)));
/** An outer wall built of two sheets: how many cells of CELL may lie between them, how many a body takes up each way, and how far from where both are the inner one may be missing. */
const HOLLOW = { wide: 4, body: 3, off: 10 };
/** Fills what lies between the two sheets of an outer wall, on each side of a storey, wherever a body fits in between. */
function solid(wall, nx, nz) {
	const was = Uint8Array.from(wall);
	const sides = [
		[nz, nx, (r, c) => r * nx + c],
		[nz, nx, (r, c) => r * nx + nx - 1 - c],
		[nx, nz, (r, c) => c * nx + r],
		[nx, nz, (r, c) => (nz - 1 - c) * nx + r],
	];
	for (const [rows, cells, at] of sides) {
		// In each row from without: where the outer sheet ends, and how far on the inner one begins.
		const sheets = Array.from({ length: rows }, (_, r) => {
			let c = 0;
			while (c < cells && !was[at(r, c)]) c++;
			if (c === cells) return null;
			while (c + 1 < cells && was[at(r, c + 1)]) c++;
			let next = c + 1;
			while (next < cells && !was[at(r, next)]) next++;
			return { ends: c, gap: next < cells && next - c - 1 <= HOLLOW.wide ? next - c - 1 : 0 };
		});
		for (let from = 0, to; from < rows; from = to) {
			to = from + 1;
			if (!sheets[from]) continue;
			while (sheets[to] && Math.abs(sheets[to].ends - sheets[to - 1].ends) <= 1) to++;
			const both = [];
			for (let r = from; r < to; r++) if (sheets[r].gap) both.push(r);
			const fits = both.some((r) => {
				const all = sheets.slice(r, Math.min(r + HOLLOW.body, to));
				return all.length === HOLLOW.body && all.every((s) => s.gap) && Math.min(...all.map((s) => s.ends + s.gap)) - Math.max(...all.map((s) => s.ends)) >= HOLLOW.body;
			});
			if (!fits) continue;
			for (let r = from; r < to; r++) {
				const near = both.reduce((a, b) => (Math.abs(b - r) < Math.abs(a - r) ? b : a));
				if (Math.abs(near - r) > HOLLOW.off) continue;
				for (let c = sheets[r].ends + 1; c <= sheets[near].ends + sheets[near].gap; c++) wall[at(r, c)] = 1;
			}
		}
	}
}
/** Slots that are filled as high as the walls about them, for nobody to be where only the right leap leads out, or none: the middle, width and depth of each and the heights of feet it stands in the way of. */
const SLOTS = { BP_Merchants_House_Half_Timber_A: [[-0.76, -15.05, 1, 0.5, -99, 1.9], [-1.86, 7.71, 0.4, 0.8, -99, 1.9], [-1.86, 9.21, 0.4, 2.2, -99, 1.2]] };
/** The walls of each storey as boxes, with the heights of feet they stand in the way of: what is low enough over a surface to be stepped onto is none. */
function storeys(by, tops, x0, z0, nx, nz, inside) {
	const area = new Map();
	tops.forEach((all, k) => {
		if (!inside(x0 + ((k % nx) + 0.5) * GRAIN, z0 + (Math.floor(k / nx) + 0.5) * GRAIN)) return;
		for (const [i, h] of all.entries()) if (h > BODY && all[i + 1] > h + BODY) area.set(Math.round(h * 10), (area.get(Math.round(h * 10)) ?? 0) + GRAIN * GRAIN);
	});
	// A storey has a floor that a square of it lies whole on, which no beams make.
	const whole = (h, side = 7) => {
		const sum = new Int32Array((nx + 1) * (nz + 1));
		for (let j = 0; j < nz; j++)
			for (let i = 0; i < nx; i++) sum[(j + 1) * (nx + 1) + i + 1] = +tops[j * nx + i].some((t) => Math.abs(t - h) < 0.15) + sum[j * (nx + 1) + i + 1] + sum[(j + 1) * (nx + 1) + i] - sum[j * (nx + 1) + i];
		for (let j = side; j <= nz; j++) for (let i = side; i <= nx; i++) if (sum[j * (nx + 1) + i] - sum[(j - side) * (nx + 1) + i] - sum[j * (nx + 1) + i - side] + sum[(j - side) * (nx + 1) + i - side] === side * side) return true;
		return false;
	};
	const levels = [0];
	for (const [h] of [...area].filter(([, a]) => a >= 4).sort((p, q) => p[0] - q[0])) if (h / 10 > levels.at(-1) + BODY && whole(h / 10)) levels.push(h / 10);
	const [a, b, c, p] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const [wx, wz] = [Math.ceil((nx * GRAIN) / CELL), Math.ceil((nz * GRAIN) / CELL)];
	const bands = levels.map((level) => BAND.map((up) => level + up));
	const storey = bands.map((band) => {
		const wall = new Uint8Array(wx * wz);
		for (const { position, index } of by.values())
			for (let t = 0; t < index.length; t += 3) {
				a.fromArray(position, index[t] * 3);
				b.fromArray(position, index[t + 1] * 3);
				c.fromArray(position, index[t + 2] * 3);
				if (Math.max(a.y, b.y, c.y) < band[0] || Math.min(a.y, b.y, c.y) > band[1]) continue;
				const k = Math.ceil(Math.max(a.distanceTo(b), b.distanceTo(c), c.distanceTo(a)) / (CELL / 3)) + 1;
				for (let i = 0; i <= k; i++)
					for (let j = 0; j <= k - i; j++) {
						p.copy(a).multiplyScalar(1 - (i + j) / k).addScaledVector(b, i / k).addScaledVector(c, j / k);
						if (p.y < band[0] || p.y > band[1]) continue;
						const [u, v] = [Math.floor((p.x - x0) / GRAIN), Math.floor((p.z - z0) / GRAIN)];
						if (u < 0 || v < 0 || u >= nx || v >= nz) continue;
						const all = tops[v * nx + u];
						const under = Math.max(-Infinity, ...all.filter((h) => h <= p.y + 0.05));
						// Just under a surface is what holds it up, as a stair's.
						if (p.y - under > CLIMB - 0.1 && !all.some((h) => h > p.y && h < p.y + 0.5)) wall[Math.floor((p.z - z0) / CELL) * wx + Math.floor((p.x - x0) / CELL)] = 1;
					}
			}
		solid(wall, wx, wz);
		return wall;
	});
	const out = [];
	for (const [l, wall] of storey.entries()) {
		const [low, over, above] = [l ? bands[l][0] - BODY : -99, storey[l + 1], levels[l + 1]];
		const put = (cells, high) => {
			for (const [i, j, w, d] of merged(cells, wx, wz)) out.push([x0 + (i + w / 2) * CELL, z0 + (j + d / 2) * CELL, w * CELL, d * CELL, low, high]);
		};
		put(over ? wall.map((v, k) => v && !over[k]) : wall, over ? Math.min(bands[l][1], above - BODY + 0.3) : bands[l][1]);
		// Up to where the wall over it begins, or one could stand on it and step up into that.
		if (over) put(wall.map((v, k) => v && over[k]), bands[l + 1][0] - BODY);
	}
	return { walls: out, levels };
}

/** How much of the open air each place on a house sees, in so many looks about it, and how much what falls on the ground beside it gives back. */
const LOOKS = 20;
const BOUNCE = 0.35;
/** A grid of the triangles of `by`, for finding what a look meets. */
function sights(by) {
	const SIZE = 0.5;
	const tris = [];
	for (const { position, index } of by.values()) for (let t = 0; t < index.length; t += 3) tris.push([0, 1, 2].map((k) => new Vector3().fromArray(position, index[t + k] * 3)));
	const lo = new Vector3(Infinity, Infinity, Infinity), hi = new Vector3(-Infinity, -Infinity, -Infinity);
	for (const tri of tris) for (const p of tri) lo.min(p), hi.max(p);
	lo.subScalar(0.01);
	const n = hi.clone().sub(lo).divideScalar(SIZE).floor().addScalar(1);
	const grid = new Map();
	tris.forEach((tri, k) => {
		const a = tri.reduce((m, p) => m.min(p), tri[0].clone()).sub(lo).divideScalar(SIZE).floor();
		const b = tri.reduce((m, p) => m.max(p), tri[0].clone()).sub(lo).divideScalar(SIZE).floor();
		for (let x = a.x; x <= b.x; x++) for (let y = a.y; y <= b.y; y++) for (let z = a.z; z <= b.z; z++) {
			const key = (z * n.y + y) * n.x + x;
			if (!grid.has(key)) grid.set(key, []);
			grid.get(key).push(k);
		}
	});
	const [e1, e2, h, q, sv] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const meets = (o, d, tri) => {
		e1.subVectors(tri[1], tri[0]);
		e2.subVectors(tri[2], tri[0]);
		h.crossVectors(d, e2);
		const a = e1.dot(h);
		if (Math.abs(a) < 1e-9) return 0;
		sv.subVectors(o, tri[0]);
		const u = sv.dot(h) / a;
		if (u < 0 || u > 1) return 0;
		q.crossVectors(sv, e1);
		const v = d.dot(q) / a;
		const t = e2.dot(q) / a;
		return v >= 0 && u + v <= 1 && t > 1e-4 ? Math.sign(a) * t : 0;
	};
	/** How far a look from `o` along `d` goes before it meets a face, less than nothing where it meets the face's back, and nothing where it meets none. */
	return (o, d) => {
		const at = o.clone().sub(lo).divideScalar(SIZE);
		const cell = at.clone().floor();
		const stepping = [d.x, d.y, d.z].map(Math.sign);
		const way = [d.x, d.y, d.z];
		const next = [0, 1, 2].map((k) => (stepping[k] ? ((cell.getComponent(k) + (stepping[k] > 0 ? 1 : 0) - at.getComponent(k)) * SIZE) / way[k] : Infinity));
		const delta = [0, 1, 2].map((k) => (stepping[k] ? SIZE / Math.abs(way[k]) : Infinity));
		const tried = new Set();
		let near = 0;
		for (let i = 0; i < 400; i++) {
			const [x, y, z] = [cell.x, cell.y, cell.z];
			if (x < 0 || y < 0 || z < 0 || x >= n.x || y >= n.y || z >= n.z) return near;
			for (const k of grid.get((z * n.y + y) * n.x + x) ?? []) {
				if (tried.has(k)) continue;
				tried.add(k);
				const t = meets(o, d, tris[k]);
				if (t && (!near || Math.abs(t) < Math.abs(near))) near = t;
			}
			const m = next[0] < next[1] ? (next[0] < next[2] ? 0 : 2) : next[1] < next[2] ? 1 : 2;
			if (near && Math.abs(near) <= next[m]) return near;
			cell.setComponent(m, cell.getComponent(m) + stepping[m]);
			next[m] += delta[m];
		}
		return near;
	};
}
/** Lays on each corner of the house how much of the open air it sees, for the light of the sky to be as much. */
function lit(doc, by) {
	const clear = sights(by);
	const looks = Array.from({ length: LOOKS }, (_, i) => {
		// About the half of a sphere over a face, each as likely as the light from there is strong.
		const [a, b] = [(i + 0.5) / LOOKS, (i * 0.618034) % 1];
		const r = Math.sqrt(a);
		return [r * Math.cos(b * Math.PI * 2), Math.sqrt(1 - a), r * Math.sin(b * Math.PI * 2)];
	});
	const [o, d, t, s, nn] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const sees = (p, n) => {
		nn.copy(n).normalize();
		t.set(Math.abs(nn.y) < 0.9 ? 0 : 1, Math.abs(nn.y) < 0.9 ? 1 : 0, 0).cross(nn).normalize();
		s.crossVectors(nn, t);
		let [got, within] = [0, 0];
		for (const [x, y, z] of looks) {
			d.copy(t).multiplyScalar(x).addScaledVector(nn, y).addScaledVector(s, z).normalize();
			o.copy(p).addScaledVector(nn, 0.03);
			const met = clear(o, d);
			if (!met) got += d.y > -0.05 ? 1 : BOUNCE;
			else if (met > -HIDDEN.near && met < 0) within++;
		}
		return within >= LOOKS * HIDDEN.share ? -1 : got / LOOKS;
	};
	const buffer = doc.getRoot().listBuffers()[0];
	let count = 0;
	for (const prim of doc.getRoot().listMeshes().flatMap((m) => m.listPrimitives())) {
		const [pos, nor, tex] = ['POSITION', 'NORMAL', 'TEXCOORD_0'].map((name) => Array.from(prim.getAttribute(name).getArray()));
		let index = Array.from(prim.getIndices().getArray());
		// A corner hidden within what lies over it, as a panel's is under the timber round it, is seen from further into its faces.
		const toward = Array.from({ length: pos.length / 3 }, () => [0, 0, 0, 0]);
		for (let k = 0; k < index.length; k++) for (const j of index.slice(k - (k % 3), k - (k % 3) + 3)) for (let c = 0; c < 3; c++) toward[index[k]][c] += pos[j * 3 + c] / 3;
		for (let k = 0; k < index.length; k++) toward[index[k]][3]++;
		const open = Array.from({ length: pos.length / 3 }, (_, i) => {
			const p = new Vector3().fromArray(pos, i * 3), n = new Vector3().fromArray(nor, i * 3);
			const [x, y, z, w] = toward[i];
			for (const f of [0, ...HIDDEN.steps]) {
				const got = sees(w ? p.clone().lerp(new Vector3(x / w, y / w, z / w), f) : p, n);
				if (got >= 0) return got;
			}
			return 0;
		});
		// Where an edge's ends see much more or less of the sky than each other, a face that long would show its diagonal: it is cut in two, and the middle seen for itself.
		const at = (i) => `${Math.round(pos[i * 3] * 200)},${Math.round(pos[i * 3 + 1] * 200)},${Math.round(pos[i * 3 + 2] * 200)}`;
		for (let pass = 0; pass < EVEN.passes; pass++) {
			const cut = new Set();
			const edge = (a, b) => [at(a), at(b)].sort().join('|');
			for (let k = 0; k < index.length; k++) {
				const [a, b] = [index[k], index[k - (k % 3) + ((k + 1) % 3)]];
				const long = Math.hypot(pos[a * 3] - pos[b * 3], pos[a * 3 + 1] - pos[b * 3 + 1], pos[a * 3 + 2] - pos[b * 3 + 2]);
				if (long > EVEN.short && Math.abs(Math.min(1, open[a] * EVEN.outdoors) - Math.min(1, open[b] * EVEN.outdoors)) > EVEN.apart) cut.add(edge(a, b));
			}
			if (!cut.size) break;
			const middles = new Map();
			const seen = new Map();
			const middle = (a, b) => {
				const key = a < b ? `${a},${b}` : `${b},${a}`;
				if (!middles.has(key)) {
					const i = pos.length / 3;
					for (let c = 0; c < 3; c++) pos.push((pos[a * 3 + c] + pos[b * 3 + c]) / 2);
					for (let c = 0; c < 3; c++) nor.push((nor[a * 3 + c] + nor[b * 3 + c]) / 2);
					for (let c = 0; c < 2; c++) tex.push((tex[a * 2 + c] + tex[b * 2 + c]) / 2);
					const where = at(i);
					if (!seen.has(where)) {
						const got = sees(new Vector3().fromArray(pos, i * 3), new Vector3().fromArray(nor, i * 3));
						seen.set(where, got >= 0 ? got : (open[a] + open[b]) / 2);
					}
					open.push(seen.get(where));
					middles.set(key, i);
				}
				return middles.get(key);
			};
			const next = [];
			for (let k = 0; k < index.length; k += 3) {
				const v = index.slice(k, k + 3);
				const m = [0, 1, 2].map((e) => (cut.has(edge(v[e], v[(e + 1) % 3])) ? middle(v[e], v[(e + 1) % 3]) : -1));
				const split = m.filter((x) => x >= 0).length;
				if (!split) next.push(...v);
				else if (split === 3) next.push(v[0], m[0], m[2], m[0], v[1], m[1], m[2], m[1], v[2], m[0], m[1], m[2]);
				else {
					// Turned so that the first edge is cut, and the second too where two are.
					const r = split === 1 ? m.findIndex((x) => x >= 0) : m.findIndex((x, e) => x >= 0 && m[(e + 1) % 3] >= 0);
					const [p, q, w] = [v[r], v[(r + 1) % 3], v[(r + 2) % 3]];
					const [mp, mq] = [m[r], m[(r + 1) % 3]];
					if (split === 1) next.push(p, mp, w, mp, q, w);
					else next.push(p, mp, w, mp, q, mq, mp, mq, w);
				}
			}
			index = next;
		}
		// What the cuts left that neither the shape nor its light needs is taken out again: corners that are one are made one first.
		const one = new Map();
		const kept = [];
		const own = index.map((i) => {
			const key = [at(i), ...[0, 1, 2].map((c) => Math.round(nor[i * 3 + c] * 1e3)), ...[0, 1].map((c) => Math.round(tex[i * 2 + c] * 1e5)), Math.round(open[i] * 1e3)].join();
			if (!one.has(key)) one.set(key, kept.push(i) - 1);
			return one.get(key);
		});
		const lit = Float32Array.from(kept, (i) => Math.min(1, open[i] * EVEN.outdoors));
		const [less] = MeshoptSimplifier.simplifyWithAttributes(Uint32Array.from(own), Float32Array.from(kept.flatMap((i) => pos.slice(i * 3, i * 3 + 3))), 3, lit, 1, [EVEN.weight], null, 0, EVEN.error, ['LockBorder']);
		const used = [...new Set(less)];
		const to = new Map(used.map((v, k) => [v, k]));
		const take = (array, n) => new Float32Array(used.flatMap((v) => array.slice(kept[v] * n, kept[v] * n + n)));
		const made = (type, array) => doc.createAccessor().setType(type).setArray(array).setBuffer(buffer);
		prim.setAttribute('POSITION', made('VEC3', take(pos, 3)));
		prim.setAttribute('NORMAL', made('VEC3', take(nor, 3)));
		prim.setAttribute('TEXCOORD_0', made('VEC2', take(tex, 2)));
		prim.setIndices(made('SCALAR', Uint32Array.from(less, (v) => to.get(v))));
		prim.setAttribute('COLOR_0', made('VEC3', new Float32Array(used.flatMap((v) => [open[kept[v]], open[kept[v]], open[kept[v]]]))));
		index = less;
		count += index.length / 3;
	}
	return count;
}
/** How far a face is cut, a pass at a time, while its edges are longer than `short` metres and their ends are lit more than `apart` apart, as OUTDOORS in src/psx.ts lights them; and how much a change in that light weighs against one in its shape, and how far either may move, as a share of its size, as the cuts are taken out again where they do nothing. */
const EVEN = { passes: 5, short: 0.25, apart: 0.1, outdoors: 2.5, weight: 0.05, error: 0.0008 };
/** A place is within something when so great a share of its looks meet a face's back nearer than `near` metres; it is then looked at again that much of the way to the middle of its faces. */
const HIDDEN = { near: 0.6, share: 0.4, steps: [0.15, 0.3, 0.5, 0.75] };

/** How much of the open air a place within `by` sees, as a corner that faces up there would. */
function opens(by) {
	const clear = sights(by);
	const d = new Vector3();
	const looks = Array.from({ length: LOOKS * 2 }, (_, i) => {
		const [a, b] = [(i + 0.5) / (LOOKS * 2), (i * 0.618034) % 1];
		const r = Math.sqrt(a);
		return [r * Math.cos(b * Math.PI * 2), Math.sqrt(1 - a), r * Math.sin(b * Math.PI * 2)];
	});
	return (at) => looks.reduce((got, [x, y, z]) => got + (clear(at, d.set(x, y, z).normalize()) ? 0 : 1), 0) / looks.length;
}

/** How far the smaller of two faces that lie over each other is lifted off the larger, in metres: past this the depth of what is drawn no longer tells them apart. */
const APART = 0.006;
/** How near one plane two faces are taken to lie on, in metres. */
const FLUSH = 0.002;
/** Whether two triangles on one plane, laid flat on `axes`, cover any of the same ground. */
function overlap(p, q, axes) {
	const flat = (t) => {
		const pts = t.map((v) => [v.getComponent(axes[0]), v.getComponent(axes[1])]);
		const [cx, cy] = [(pts[0][0] + pts[1][0] + pts[2][0]) / 3, (pts[0][1] + pts[1][1] + pts[2][1]) / 3];
		// A little in from its edges, so that those that only meet are not taken to lie over each other.
		return pts.map(([x, y]) => [cx + (x - cx) * 0.98, cy + (y - cy) * 0.98]);
	};
	const [a, b] = [flat(p), flat(q)];
	for (const tri of [a, b])
		for (let i = 0; i < 3; i++) {
			const [x0, y0] = tri[i], [x1, y1] = tri[(i + 1) % 3];
			const [nx, ny] = [y1 - y0, x0 - x1];
			const span = (pts) => pts.map(([x, y]) => x * nx + y * ny);
			const [sa, sb] = [span(a), span(b)];
			if (Math.max(...sa) <= Math.min(...sb) + 1e-9 || Math.max(...sb) <= Math.min(...sa) + 1e-9) return false;
		}
	return true;
}
/** Lifts the smaller of every two faces facing the same way on one plane that lie over each other off the larger, or the two would flicker through each other. Returns how many were. */
function unfight(by) {
	const tris = [];
	for (const g of by.values())
		for (let t = 0; t < g.index.length; t += 3) {
			const v = [0, 1, 2].map((k) => new Vector3().fromArray(g.position, g.index[t + k] * 3));
			const n = new Vector3().subVectors(v[1], v[0]).cross(new Vector3().subVectors(v[2], v[0]));
			const area = n.length() / 2;
			if (area < 1e-6) continue;
			n.normalize();
			tris.push({ g, t, v, n, d: n.dot(v[0]), area });
		}
	const cells = new Map();
	tris.forEach((tri, k) => {
		const lo = tri.v.reduce((m, p) => m.min(p), tri.v[0].clone()).floor();
		const hi = tri.v.reduce((m, p) => m.max(p), tri.v[0].clone()).floor();
		const plane = [tri.n.x, tri.n.y, tri.n.z].map((x) => Math.round(x * 40)).join();
		for (let x = lo.x; x <= hi.x; x++) for (let y = lo.y; y <= hi.y; y++) for (let z = lo.z; z <= hi.z; z++) {
			const key = `${plane}|${x},${y},${z}`;
			if (!cells.has(key)) cells.set(key, []);
			cells.get(key).push(k);
		}
	});
	const lifted = new Map();
	const tried = new Set();
	for (const all of cells.values())
		for (let i = 0; i < all.length; i++)
			for (let j = i + 1; j < all.length; j++) {
				const [p, q] = [tris[all[i]], tris[all[j]]];
				const pair = all[i] * tris.length + all[j];
				if (tried.has(pair)) continue;
				tried.add(pair);
				if (p.n.dot(q.n) < 0.999 || Math.abs(p.d - q.d) > FLUSH) continue;
				const axis = [Math.abs(p.n.x), Math.abs(p.n.y), Math.abs(p.n.z)];
				const most = axis.indexOf(Math.max(...axis));
				if (!overlap(p.v, q.v, [0, 1, 2].filter((k) => k !== most))) continue;
				// Under every larger one it lies on, so that three that lie over each other are three apart.
				const [small, large] = p.area < q.area || (p.area === q.area && all[i] < all[j]) ? [p, q] : [q, p];
				lifted.set(small, (lifted.get(small) ?? 0) + 1);
			}
	for (const [{ g, t, n: way }, under] of lifted) {
		const n = way.clone().multiplyScalar(APART * under);
		// Its corners are its own, or lifting them would bend what else meets there.
		const first = g.position.length / 3;
		for (let k = 0; k < 3; k++) {
			const i = g.index[t + k];
			g.position.push(g.position[i * 3] + n.x * APART, g.position[i * 3 + 1] + n.y * APART, g.position[i * 3 + 2] + n.z * APART);
			g.normal.push(g.normal[i * 3], g.normal[i * 3 + 1], g.normal[i * 3 + 2]);
			g.uv.push(g.uv[i * 2], g.uv[i * 2 + 1]);
			g.index[t + k] = first + k;
		}
	}
	return lifted.size;
}

/** The fewest boxes `[i, j, w, d]` in cells that cover what is set in a grid. */
function merged(full, nx, nz) {
	const left = Uint8Array.from(full);
	const boxes = [];
	for (let j = 0; j < nz; j++)
		for (let i = 0; i < nx; i++) {
			if (!left[j * nx + i]) continue;
			let w = 1;
			while (i + w < nx && left[j * nx + i + w]) w++;
			let d = 1;
			while (j + d < nz && left.subarray((j + d) * nx + i, (j + d) * nx + i + w).every(Boolean)) d++;
			for (let v = j; v < j + d; v++) left.fill(0, v * nx + i, v * nx + i + w);
			boxes.push([i, j, w, d]);
		}
	return boxes;
}

/** How high each step of the stair before a door is and how deep, and how far below the floor the stair and the stone under the house go, in metres. */
const RISE = 0.2;
const TREAD = 0.32;
const STAIR = -1.6;
const DEEP = -3;
/** How wide a gap in its walls has to be to be a doorway, and how wide its stair may be; and how far from a door the outside may be, for it to lead out. */
const WIDEST = [0.65, 3.2];
const REACH = 6;
/** How far the stone under a house stands out from its walls. */
const LIP = 0.08;
/** How far the top of the foundation is under the lowest door's sill, and a door's landing under its own, in metres: no nearer, or they would flicker through what lies over them. */
const SUNK = 0.06;
const LAID = 0.02;
const STONE = '/Game/MRPGT/MedievalBuildings01/MaterialInstances/M_StoneWall1.M_StoneWall1';
/** A face of four corners, turned to look along `n`, its picture laid one tile to two metres. */
function quad(g, corners, n) {
	const first = g.position.length / 3;
	const [a, b, c] = corners.map((k) => new Vector3(...k));
	const flip = new Vector3().subVectors(b, a).cross(new Vector3().subVectors(c, a)).dot(new Vector3(...n)) < 0;
	const side = Math.abs(n[1]) > 0.5 ? [0, 2] : Math.abs(n[0]) > 0.5 ? [2, 1] : [0, 1];
	for (const k of corners) {
		g.position.push(...k);
		g.normal.push(...n);
		g.uv.push(k[side[0]] / 2, -k[side[1]] / 2);
	}
	const order = flip ? [0, 2, 1, 0, 3, 2] : [0, 1, 2, 0, 2, 3];
	for (const o of order) g.index.push(first + o);
}
/** The sides of a block from `top` down to the stone's foot, and its top if asked: x and z its least and most. */
function block(g, [xa, xb], [za, zb], top, lid) {
	quad(g, [[xa, DEEP, za], [xb, DEEP, za], [xb, top, za], [xa, top, za]], [0, 0, -1]);
	quad(g, [[xa, DEEP, zb], [xb, DEEP, zb], [xb, top, zb], [xa, top, zb]], [0, 0, 1]);
	quad(g, [[xa, DEEP, za], [xa, DEEP, zb], [xa, top, zb], [xa, top, za]], [-1, 0, 0]);
	quad(g, [[xb, DEEP, za], [xb, DEEP, zb], [xb, top, zb], [xb, top, za]], [1, 0, 0]);
	if (lid) quad(g, [[xa, top, za], [xb, top, za], [xb, top, zb], [xa, top, zb]], [0, 1, 0]);
}

// Unreal is Z up and left-handed, in centimetres; glTF is Y up and right-handed, in metres: Y and Z trade places.
const SWAP = new Matrix4().set(1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1);
function placed({ t, r, s }) {
	const unreal = new Matrix4().compose(new Vector3(...t).multiplyScalar(0.01), new Quaternion(...r), new Vector3(...s));
	return new Matrix4().multiplyMatrices(SWAP, unreal).multiply(SWAP);
}

/** The base colour of a material, as a small tiling picture. */
async function picture(material, side = SIDE, few = true) {
	const row = materials[material];
	if (/M_Daub_Master/.test(row?.parent ?? '')) return { cut: false, png: await daub(row) };
	if (material === SKIRT.key) return { cut: true, png: await skirting(side) };
	const texture = row && (row.textures.Albedo ?? row.textures['Base Albedo'] ?? row.textures.BaseColor ?? row.textures['Base Color'] ?? Object.entries(row.textures).find(([k]) => /albedo|base|diffuse|colou?r/i.test(k))?.[1]);
	const file = texture && join(FROM, 'textures', `${texture.split('.').pop()}.png`);
	if (!file || !existsSync(file)) return null;
	// Its own opacity, where it is cut out by one, scaled as the template scales it.
	const mask = row.textures.Opacity && /With_Opacity/.test(row.parent ?? '') && join(FROM, 'textures', `${row.textures.Opacity.split('.').pop()}.png`);
	const alpha = mask && existsSync(mask) ? await sharp(mask).resize(side, side).extractChannel(0).linear(row.scalars['Opacity Multiplier'] ?? 1, 0).raw().toBuffer() : null;
	const { channels, isOpaque } = alpha ? { channels: [], isOpaque: false } : await sharp(file).stats();
	const cut = alpha ? (await sharp(alpha, { raw: { width: side, height: side, channels: 1 } }).stats()).channels[0].min < 128 : channels.length === 4 && !isOpaque && channels[3].min < 128;
	const raw = { width: side, height: side, channels: 1 };
	const rgb = await sharp(file).resize(side, side).toColourspace('srgb').removeAlpha().raw().toBuffer();
	const map = (pattern, named, channels) => {
		const name = row.textures[pattern.source[0].toUpperCase() + pattern.source.slice(1)] ?? Object.entries(row.textures).find(([k]) => pattern.test(k))?.[1];
		// Where there is none the template puts a plain white or a noise, which is no map.
		const at = name && named.test(name.split('.').pop()) && join(FROM, 'textures', `${name.split('.').pop()}.png`);
		const image = at && existsSync(at) && sharp(at).resize(side, side).toColourspace('srgb');
		return image ? (channels === 1 ? image.extractChannel(0) : image.removeAlpha()).raw().toBuffer() : null;
	};
	relieve(rgb, side, await map(/normal/i, /normal|nrm|_n$/i, 3), await map(/metal/i, /metal/i, 1), row.scalars.Metallic ?? 1);
	const own = cut && !alpha ? await sharp(file).resize(side, side).extractChannel(3).raw().toBuffer() : alpha;
	const image = sharp(rgb, { raw: { ...raw, channels: 3 } });
	return { cut, png: await (cut ? image.joinChannel(own, { raw }) : image).png(side > SIDE && !few ? {} : { palette: true, colours: COLOURS }).toBuffer() };
}

async function daub(row) {
	const { side } = DAUB;
	const read = (name) => sharp(join(FROM, 'textures', `${row.textures[name].split('.').pop()}.png`)).resize(side, side).toColourspace('srgb').removeAlpha().raw().toBuffer();
	const [face, mud, grunge] = await Promise.all(['Base Albedo', 'Base Color', 'Dirt Mask'].map(read));
	const tint = row.vectors['Base Daub Color Tint'].slice(0, 3).map((v) => v * row.scalars['Stain Brightness']);
	const linear = (v) => (v / 255) ** 2.2;
	const out = Buffer.alloc(side * side * 3);
	for (let i = 0; i < side * side; i++) {
		const g = (grunge[i * 3] / 255) * DAUB.dirt;
		for (let k = 0; k < 3; k++) out[i * 3 + k] = Math.round(255 * Math.min(1, linear(face[i * 3 + k]) * tint[k] * (1 - g) + linear(mud[i * 3 + k]) * g) ** (1 / 2.2));
	}
	return sharp(out, { raw: { width: side, height: side, channels: 3 } }).png({ palette: true, colours: DAUB.colours }).toBuffer();
}

/** Ivy up a house's outer walls: how many plants, by how many metres of wall, and of how many triangles together; how high each grows and how far apart they root, in metres; and how far in front of or behind its root the wall may be. */
const IVY = { each: 14, most: 4, drawn: 8000, high: [2.4, 4.6], apart: 3, reach: 0.35, clear: 0.5 };
/** The earth about a house's stone, up its foot and out over the ground the valley levels for it, PLINTH in src/valley.ts under its lowest sill: how far up and out, and how many metres of it one picture spans. */
const SKIRT = { key: 'skirt', plinth: 0.3, up: 0.13, out: 0.4, over: 0.025, tile: 1.5 };
/** Mud and moss, thickest where stone meets ground and frayed out to nothing up the stone and over the ground; it runs on round the picture's sides. */
async function skirting(side) {
	const knee = SKIRT.up / (SKIRT.up + SKIRT.out);
	const at = random(11);
	const lattice = (n) => Array.from({ length: n * n }, () => at());
	const octaves = [[4, 0.5, lattice(4)], [8, 0.3, lattice(8)], [16, 0.2, lattice(16)]];
	const noise = (u, v) =>
		octaves.reduce((sum, [n, w, grid]) => {
			const [x, y] = [u * n, v * n];
			const [i, j] = [Math.floor(x), Math.floor(y)];
			const [fx, fy] = [x - i, y - j].map((f) => f * f * (3 - 2 * f));
			const g = (a, b) => grid[((b % n) + n) % n * n + (((a % n) + n) % n)];
			return sum + w * (g(i, j) * (1 - fx) * (1 - fy) + g(i + 1, j) * fx * (1 - fy) + g(i, j + 1) * (1 - fx) * fy + g(i + 1, j + 1) * fx * fy);
		}, 0);
	const grit = lattice(64);
	const mud = [[104, 88, 62], [120, 102, 72], [90, 98, 60], [76, 88, 54]];
	const out = Buffer.alloc(side * side * 4);
	for (let y = 0; y < side; y++)
		for (let x = 0; x < side; x++) {
			const [u, v] = [x / side, (y + 0.5) / side];
			const n = noise(u, v);
			const from = v < knee ? (knee - v) / knee : (v - knee) / (1 - knee);
			if (n < 0.3 + from * 0.6) continue;
			const c = mud[Math.min(3, Math.floor(noise(u + 0.37, v * 2) * 4.4))];
			const shade = 0.76 + 0.25 * noise(u * 2 + 0.5, v * 2 + 0.5) + 0.08 * grit[Math.floor(v * 64) * 64 + Math.floor(u * 64)];
			out.set([...c.map((k) => Math.min(255, Math.round(k * shade))), 255], (y * side + x) * 4);
		}
	return sharp(out, { raw: { width: side, height: side, channels: 4 } }).png({ palette: true, colours: COLOURS }).toBuffer();
}
/** A band of earth about the stone where `under` of a grid of `nx` by `nz` squares of GRAIN from `x0`, `z0` meets the ground at `y`, along each of its edges. */
function skirt(under, nx, nz, x0, z0, y) {
	const g = { position: [], normal: [], uv: [], index: [] };
	const has = (i, j) => i >= 0 && j >= 0 && i < nx && j < nz && under[j * nx + i];
	// Each run of edges with the ground on one side, `n` the way out of it.
	const runs = [];
	for (const [di, dj] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
		const along = di ? [0, 1] : [1, 0];
		for (let a = 0; a < (di ? nx : nz); a++) {
			let start = -1;
			for (let b = 0; b <= (di ? nz : nx); b++) {
				const [i, j] = di ? [a, b] : [b, a];
				const edge = b < (di ? nz : nx) && has(i, j) && !has(i + di, j + dj);
				if (edge && start < 0) start = b;
				if (!edge && start >= 0) {
					const line = (k) => (di ? [x0 + (a + (di > 0 ? 1 : 0)) * GRAIN, z0 + k * GRAIN] : [x0 + k * GRAIN, z0 + (a + (dj > 0 ? 1 : 0)) * GRAIN]);
					runs.push({ from: line(start), to: line(b), n: [di, dj], along });
					start = -1;
				}
			}
		}
	}
	for (const { from, to, n } of runs) {
		const long = Math.hypot(to[0] - from[0], to[1] - from[1]);
		const pieces = Math.max(1, Math.ceil(long / 0.5));
		const knee = SKIRT.up / (SKIRT.up + SKIRT.out);
		// Down the stone's face, then out over the ground.
		const rows = [[0.01, y + SKIRT.up, 0, [n[0], 0, n[1]]], [0.01, y + SKIRT.over, knee, [n[0], 0, n[1]]], [0.01, y + SKIRT.over, knee, [0, 1, 0]], [SKIRT.out, y + SKIRT.over, 1, [0, 1, 0]]];
		for (const pair of [[0, 1], [2, 3]]) {
			const first = g.position.length / 3;
			for (let k = 0; k <= pieces; k++) {
				const t = k / pieces;
				const [px, pz] = [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
				for (const r of pair) {
					const [off, high, v, normal] = rows[r];
					g.position.push(px + n[0] * off, high, pz + n[1] * off);
					g.normal.push(...normal);
					g.uv.push((t * long) / SKIRT.tile, v);
				}
			}
			for (let k = 0; k < pieces; k++) {
				const [a, b, c, d] = [first + k * 2, first + k * 2 + 1, first + k * 2 + 2, first + k * 2 + 3];
				const tri = [a, b, c, b, d, c];
				// Each face turned to look along its own normal.
				const [pa, pb, pc] = [a, b, c].map((i) => new Vector3().fromArray(g.position, i * 3));
				const facing = new Vector3().subVectors(pb, pa).cross(new Vector3().subVectors(pc, pa)).dot(new Vector3().fromArray(g.normal, a * 3)) > 0;
				g.index.push(...(facing ? tri : [a, c, b, b, c, d]));
			}
		}
	}
	return g;
}
/** The ivy on the outer walls of what `by` holds, kept off `doors` and `windows` and out of what is `inside`, rooted on its stone at `foot`. */
function ivy(name, by, doors, windows, foot, inside) {
	const sight = sights(by);
	const at = random([...name].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 16777619), 2166136261));
	const lo = new Vector3(Infinity, Infinity, Infinity), hi = new Vector3(-Infinity, -Infinity, -Infinity);
	for (const { position } of by.values()) for (let i = 0; i < position.length; i += 3) lo.min(new Vector3().fromArray(position, i)), hi.max(new Vector3().fromArray(position, i));
	// A look from without is begun where it comes within.
	const look = (o, d) => {
		let t = 0;
		for (let k = 0; k < 3; k++) {
			const [a, b, w] = [lo.getComponent(k) + 0.001, hi.getComponent(k) - 0.001, d.getComponent(k)];
			const v = o.getComponent(k);
			if (w) t = Math.max(t, Math.min((a - v) / w, (b - v) / w));
		}
		const met = sight(o.clone().addScaledVector(d, t), d);
		return met > 0 ? met + t : met;
	};
	// Where a look in from beyond each side first meets a wall standing up out of the ground.
	const roots = [];
	for (const [axis, sign] of [[0, 1], [0, -1], [2, 1], [2, -1]]) {
		const across = 2 - axis;
		const n = new Vector3().setComponent(axis, sign);
		for (let s = lo.getComponent(across) + 0.6; s < hi.getComponent(across) - 0.6; s += 0.5) {
			const o = new Vector3().setComponent(axis, sign > 0 ? hi.getComponent(axis) + 1 : lo.getComponent(axis) - 1).setComponent(across, s).setY(0.4);
			const t = look(o, n.clone().negate());
			if (t <= 0) continue;
			const p = o.clone().addScaledVector(n, -t);
			if (doors.some(({ c, wide }) => Math.hypot(p.x - c.x, p.z - c.z) < wide / 2 + 1.2)) continue;
			roots.push({ p, n });
		}
	}
	const many = Math.min(IVY.most, Math.max(1, Math.round((2 * (hi.x - lo.x + hi.z - lo.z)) / IVY.each)));
	const plants = [];
	const taken = [];
	while (plants.length < many && roots.length) {
		const { p, n } = roots.splice(Math.floor(at() * roots.length), 1)[0];
		if (taken.some((o) => o.distanceTo(p) < IVY.apart)) continue;
		const met = (o, d) => {
			const t = look(o, d);
			return Math.abs(t - 1) < IVY.reach ? t : 0;
		};
		// A look in through a doorway meets the far wall's inner side, with the room before it.
		const within = (c) => inside(c.x + n.x * IVY.clear, c.z + n.z * IVY.clear);
		const barred = (c) => within(c) || doors.some(({ c: d, wide, sill, head }) => Math.hypot(c.x - d.x, c.z - d.z) < wide / 2 + 0.3 && c.y < sill + head + 0.4) || windows.some((w) => w.distanceToPoint(c) < 0.14);
		const plant = grow({ at: p.clone().setY(foot), out: n }, IVY.high[0] + at() * (IVY.high[1] - IVY.high[0]), met, Math.floor(at() * 2 ** 32), barred);
		if (plant.sprays.length < 12 || leaved([...plants, plant]).index.count / 3 >= IVY.drawn) continue;
		taken.push(p);
		plants.push(plant);
	}
	return plants;
}

/** The windows that parts at a house's walls are in: leaves that touch shut one together. What stands behind a wall is none, as a leaf that is swung open. */
function glazing(parts, inside, by) {
	const sight = sights(by);
	const last = ({ mesh }) => mesh.split('.').pop();
	const all = [];
	for (const { box } of parts.filter((p) => SHUTTER.test(last(p)))) {
		const same = all.filter((w) => w.box.clone().expandByScalar(PAIRED.apart).intersectsBox(box) && ['min', 'max'].every((end) => Math.abs(w.box[end].y - box[end].y) < PAIRED.higher));
		const one = { box: box.clone(), boards: [box] };
		for (const w of same) {
			one.box.union(w.box);
			one.boards.push(...w.boards);
			all.splice(all.indexOf(w), 1);
		}
		all.push(one);
	}
	for (const { mesh, box } of parts) if (HOLDS.test(mesh)) all.find((w) => w.box.clone().expandByScalar(PAIRED.apart).intersectsBox(box))?.boards.push(box);
	return all.flatMap(({ box, boards }) => {
		const [at, size] = [box.getCenter(new Vector3()), box.getSize(new Vector3())];
		const n = size.x < size.z ? new Vector3(1, 0, 0) : new Vector3(0, 0, 1);
		// The wall it is in counts as inside on both of its sides, and an overhang has more of the house on its inner one. Over a yard neither has any.
		const within = (k) => Array.from({ length: 38 }, (_, i) => 0.3 + i / 10).filter((t) => inside(at.x + n.x * k * t, at.z + n.z * k * t)).length;
		// One between two wings of the house has a wall behind it, and stays shut.
		if (Math.min(within(1), within(-1)) > 19) return [];
		const more = within(1) - within(-1) || -(at.x * n.x + at.z * n.z);
		const out = more > 0 ? -1 : 1;
		const [wide, high] = [Math.max(size.x, size.z), size.y];
		// Looked in at from half a metre before it, what is nearer than its leading is wall.
		const looks = Array.from({ length: 12 }, (_, i) => (i - 5.5) / 6.5);
		const met = looks.flatMap((a) =>
			looks.map((b) => Math.abs(sight(at.clone().addScaledVector(n, out * 0.5).add(new Vector3((n.z * a * wide) / 2, (b * high) / 2, (n.x * a * wide) / 2)), n.clone().multiplyScalar(-out)))),
		);
		// A frame and its bars take up to half of one.
		if (met.filter((t) => t > 0 && t < 0.33).length > met.length * 0.65) return [];
		return {
			at: at.toArray().map(round),
			out: [n.x * out || 0, 0, n.z * out || 0],
			wide: round(wide),
			high: round(high),
			boards: boards.map((b) => [...b.getCenter(new Vector3()).toArray(), ...b.getSize(new Vector3()).multiplyScalar(0.5).toArray()].map(round)),
		};
	});
}

/** Whether what is so far from the middle of a window hangs before its glass, in metres. */
const veiled = ({ out, wide, high }, x, y, z) => Math.abs(x * out[0] + z * out[2]) < 0.45 && Math.abs(x * out[2] - z * out[0]) < wide / 2 && Math.abs(y) < high / 2;

/** Adds the geometry of `own` to `into`, each to its material's, under `as` after its key. */
function gather(into, own, as = '') {
	for (const [key, g] of own) {
		if (!into.has(key + as)) into.set(key + as, { position: [], normal: [], uv: [], index: [] });
		const out = into.get(key + as);
		const first = out.position.length / 3;
		for (let i = 0; i < g.position.length; i++) out.position.push(g.position[i]);
		for (let i = 0; i < g.normal.length; i++) out.normal.push(g.normal[i]);
		for (let i = 0; i < g.uv.length; i++) out.uv.push(g.uv[i]);
		for (let i = 0; i < g.index.length; i++) out.index.push(g.index[i] + first);
	}
}

/** The side each picture of what `by` holds needs, by how large it is laid on it. */
function finer(by) {
	const laid = new Map();
	for (const [whole, { position: p, uv, index }] of by) {
		const key = whole.split('#')[0];
		if (!laid.has(key)) laid.set(key, { area: 0, tiles: 0 });
		const of = laid.get(key);
		const at = (i) => new Vector3().fromArray(p, i * 3);
		for (let i = 0; i < index.length; i += 3) {
			const [a, b, c] = index.slice(i, i + 3);
			of.area += at(b).sub(at(a)).cross(at(c).sub(at(a))).length() / 2;
			of.tiles += Math.abs((uv[b * 2] - uv[a * 2]) * (uv[c * 2 + 1] - uv[a * 2 + 1]) - (uv[c * 2] - uv[a * 2]) * (uv[b * 2 + 1] - uv[a * 2 + 1])) / 2;
		}
	}
	return new Map([...laid].map(([key, { area, tiles }]) => {
		const side = 2 ** Math.ceil(Math.log2(NEAR.texels * Math.sqrt(area / Math.max(tiles, 1e-9))));
		return [key, Math.max(SIDE, Math.min(area < NEAR.least ? NEAR.small : NEAR.most, side))];
	}));
}

/** One mesh of a primitive per material, as `by` holds them. */
async function made(name, by, { tags = new Map(), sides = new Map(), near = false } = {}) {
	const doc = new Document();
	const buffer = doc.createBuffer();
	const scene = doc.createScene(name);
	const mesh = doc.createMesh(name);
	scene.addChild(doc.createNode(name).setMesh(mesh));
	const seens = new Map();
	for (const [whole, g] of by) {
		// A key may say after `#` which of many things of one material it is.
		const key = whole.split('#')[0];
		const material = doc.createMaterial(key.split('.').pop()).setRoughnessFactor(1).setMetallicFactor(0);
		if (!seens.has(key)) seens.set(key, await picture(key, sides.get(key), !near));
		const seen = seens.get(key);
		if (seen) material.setBaseColorTexture(doc.createTexture(key.split('.').pop()).setImage(seen.png).setMimeType('image/png'));
		if (seen?.cut) material.setAlphaMode('MASK').setAlphaCutoff(0.5).setDoubleSided(true);
		mesh.addPrimitive(
			doc
				.createPrimitive()
				.setMaterial(material)
				.setAttribute('POSITION', doc.createAccessor().setType('VEC3').setArray(new Float32Array(g.position)).setBuffer(buffer))
				.setAttribute('NORMAL', doc.createAccessor().setType('VEC3').setArray(new Float32Array(g.normal)).setBuffer(buffer))
				.setAttribute('TEXCOORD_0', doc.createAccessor().setType('VEC2').setArray(new Float32Array(g.uv)).setBuffer(buffer))
				.setIndices(doc.createAccessor().setType('SCALAR').setArray(new Uint32Array(g.index)).setBuffer(buffer))
				.setExtras(tags.get(whole) ?? {}),
		);
	}
	return doc;
}

/** Draws `by` as one mesh in `called`.glb, lit by what all of `lights` lets through, with no more than about `budget` triangles. */
async function drawing(name, called, by, budget, lights, rough = ROUGHEST, own = {}) {
	const doc = await made(name, by, own);
	const before = by.values().reduce((n, g) => n + g.index.length / 3, 0);
	await MeshoptSimplifier.ready;
	await doc.transform(weld());
	if (rough)
		for (const p of doc.getRoot().listMeshes().flatMap((m) => m.listPrimitives())) {
			const scale = MeshoptSimplifier.getScale(Float32Array.from(p.getAttribute('POSITION').getArray()), 3);
			simplifyPrimitive(p, { simplifier: MeshoptSimplifier, ratio: Math.min(0.5, budget / before), error: Math.min(rough, TRUE / scale), lockBorder: true });
		}
	const after = doc
		.getRoot()
		.listMeshes()
		.flatMap((m) => m.listPrimitives())
		.reduce((n, p) => n + p.getIndices().getCount() / 3, 0);
	mkdirSync(OUT, { recursive: true });
	await atlas(doc, own.near);
	const drawn = lit(doc, lights);
	// Fine enough that what was lifted apart stays apart.
	await doc.transform(meshopt({ encoder: MeshoptEncoder, level: 'high', quantizePosition: 16 }));
	const file = join(OUT, `${called}.glb`);
	await io.write(file, doc);
	return { before, after, drawn, file };
}

/** How many texels of each picture's own edge, wrapped round, keep the next one out of it from afar. */
const GUTTER = 4;
/** Every picture of a house on one page, and every triangle cut where its picture would repeat, so that the whole house is one draw. */
async function atlas(doc, near = false) {
	const root = doc.getRoot();
	const prims = root.listMeshes().flatMap((m) => m.listPrimitives());
	// One picture for each material of its name, however many things have it.
	const named = new Map(prims.map((p) => [p.getMaterial().getName(), p.getMaterial()]));
	const materials = [...named.values()];
	const sides = await Promise.all(materials.map(async (m) => {
		const image = m.getBaseColorTexture()?.getImage();
		return image ? (await sharp(image).metadata()).width : SIDE;
	}));
	// Laid in rows, the largest first.
	const order = materials.map((_, k) => k).sort((a, b) => sides[b] - sides[a]);
	// The finer a picture, the nearer its neighbours would show at its edges.
	const gutter = near ? GUTTER * (NEAR.most / SIDE) : GUTTER;
	const wide = Math.max(sides[order[0]] + gutter * 2, Math.ceil(Math.sqrt(sides.reduce((n, s) => n + (s + gutter * 2) ** 2, 0)) / (SIDE + gutter * 2)) * (SIDE + gutter * 2));
	const where = [];
	let [x, y, row] = [0, 0, 0];
	for (const k of order) {
		const step = sides[k] + gutter * 2;
		if (x + step > wide) [x, y, row] = [0, y + row, 0];
		where[k] = [x, y];
		[x, row] = [x + step, Math.max(row, step)];
	}
	const high = y + row;
	const tiles = await Promise.all(
		materials.map(async (m, k) => {
			const image = m.getBaseColorTexture()?.getImage();
			const input = image ? sharp(image).ensureAlpha() : sharp({ create: { width: SIDE, height: SIDE, channels: 4, background: { r: 128, g: 120, b: 110, alpha: 1 } } });
			const tile = await input.extend({ top: gutter, bottom: gutter, left: gutter, right: gutter, extendWith: 'repeat' }).png().toBuffer();
			return { input: tile, left: where[k][0], top: where[k][1] };
		}),
	);
	const whole = sharp({ create: { width: wide, height: high, channels: 4, background: { r: 0, g: 0, b: 0, alpha: 0 } } }).composite(tiles);
	const page = await (near ? whole.webp({ quality: 86, alphaQuality: 100, effort: 6 }) : whole.png({ palette: true, colours: 256 })).toBuffer();
	if (near) doc.createExtension(EXTTextureWebP).setRequired(true);
	// What is cut out of its picture apart from what is not, which is drawn whole; and each thing apart that says what it is.
	const outs = new Map();
	const clip = (poly, axis, at, keep) => {
		const all = [];
		poly.forEach((a, i) => {
			const b = poly[(i + 1) % poly.length];
			const [da, db] = [(a.t[axis] - at) * keep, (b.t[axis] - at) * keep];
			if (da >= 0) all.push(a);
			if (da >= 0 !== db >= 0) {
				const k = da / (da - db);
				const mix = (x, y) => x.map((v, n) => v + (y[n] - v) * k);
				all.push({ p: mix(a.p, b.p), n: mix(a.n, b.n), t: mix(a.t, b.t) });
			}
		});
		return all;
	};
	for (const prim of prims) {
		const k = materials.indexOf(named.get(prim.getMaterial().getName()));
		const cut = prim.getMaterial().getAlphaMode() === 'MASK';
		const tag = JSON.stringify(prim.getExtras());
		if (!outs.has(`${cut}${tag}`)) outs.set(`${cut}${tag}`, { cut, extras: prim.getExtras(), position: [], normal: [], uv: [] });
		const out = outs.get(`${cut}${tag}`);
		const [ox, oy] = [where[k][0] + gutter, where[k][1] + gutter];
		const side = sides[k];
		const [position, normal, uv] = ['POSITION', 'NORMAL', 'TEXCOORD_0'].map((a) => prim.getAttribute(a));
		const index = prim.getIndices().getArray();
		const corner = (i) => ({ p: position.getElement(i, []), n: normal.getElement(i, []), t: uv ? uv.getElement(i, []) : [0.5, 0.5] });
		for (let f = 0; f < index.length; f += 3) {
			const tri = [corner(index[f]), corner(index[f + 1]), corner(index[f + 2])];
			const [u, v] = [0, 1].map((a) => tri.map((c) => c.t[a]));
			const [i0, i1, j0, j1] = [Math.floor(Math.min(...u)), Math.ceil(Math.max(...u)), Math.floor(Math.min(...v)), Math.ceil(Math.max(...v))];
			const many = (i1 - i0) * (j1 - j0) > 256;
			for (let i = i0; i < Math.max(i1, i0 + 1); i++)
				for (let j = j0; j < Math.max(j1, j0 + 1); j++) {
					let poly = many ? tri : clip(clip(clip(clip(tri, 0, i, 1), 0, i + 1, -1), 1, j, 1), 1, j + 1, -1);
					if (poly.length < 3) continue;
					const [ci, cj] = many ? [Math.floor(u.reduce((a, b) => a + b) / 3), Math.floor(v.reduce((a, b) => a + b) / 3)] : [i, j];
					for (let n = 1; n < poly.length - 1; n++)
						for (const c of [poly[0], poly[n], poly[n + 1]]) {
							out.position.push(...c.p);
							out.normal.push(...c.n);
							const [a, b] = [Math.min(1, Math.max(0, c.t[0] - ci)), Math.min(1, Math.max(0, c.t[1] - cj))];
							out.uv.push((ox + a * side) / wide, (oy + b * side) / high);
						}
					if (many) i = j = Infinity;
				}
		}
	}
	const buffer = root.listBuffers()[0];
	const texture = doc.createTexture('house').setImage(page).setMimeType(near ? 'image/webp' : 'image/png');
	const mesh = root.listMeshes()[0];
	for (const m of root.listMeshes()) for (const p of m.listPrimitives()) p.dispose();
	let count = 0;
	const looks = [false, true].map((cut) => {
		const material = doc.createMaterial(cut ? 'house cut' : 'house').setRoughnessFactor(1).setMetallicFactor(0).setBaseColorTexture(texture);
		if (cut) material.setAlphaMode('MASK').setAlphaCutoff(0.5).setDoubleSided(true);
		return material;
	});
	[...outs.values()].sort((a, b) => a.cut - b.cut).forEach((out) => {
		const n = out.position.length / 3;
		if (!n) return;
		count += n;
		mesh.addPrimitive(
			doc
				.createPrimitive()
				.setMaterial(looks[+out.cut])
				.setExtras(out.extras)
				.setAttribute('POSITION', doc.createAccessor().setType('VEC3').setArray(new Float32Array(out.position)).setBuffer(buffer))
				.setAttribute('NORMAL', doc.createAccessor().setType('VEC3').setArray(new Float32Array(out.normal)).setBuffer(buffer))
				.setAttribute('TEXCOORD_0', doc.createAccessor().setType('VEC2').setArray(new Float32Array(out.uv)).setBuffer(buffer))
				.setIndices(doc.createAccessor().setType('SCALAR').setArray(Uint32Array.from({ length: n }, (_, i) => i)).setBuffer(buffer)),
		);
	});
	await doc.transform(prune(), weld());
	return count / 3;
}

const round = (n) => Math.round(n * 100) / 100;
for (const [name, house] of Object.entries(houses)) {
	if (ONLY && !ONLY.includes(name)) continue;
	const root = placed(house.root).invert();
	const by = new Map();
	// Where its frame and walls are, so that shutters and grills left out in the air by a wall the template hides go too.
	const built = new Set();
	const near = (v) => [Math.floor(v.x / CLOSE), Math.floor(v.y / CLOSE), Math.floor(v.z / CLOSE)];
	for (const part of house.parts) {
		if (INSIDE.test(part.mesh) || FITTED.test(part.mesh)) continue;
		const at = new Matrix4().multiplyMatrices(root, placed(part));
		const v = new Vector3();
		for (const prim of await piece(part.mesh))
			for (let i = 0; i < prim.position.length; i += 3) built.add(near(v.fromArray(prim.position, i).applyMatrix4(at)).join());
	}
	const against = (v) => {
		const [i, j, k] = near(v);
		for (let a = -1; a <= 1; a++) for (let b = -1; b <= 1; b++) for (let c = -1; c <= 1; c++) if (built.has(`${i + a},${j + b},${k + c}`)) return true;
		return false;
	};
	const leaves = [];
	const loose = [];
	const frames = [];
	const fitted = [];
	const goods = [];
	const trinkets = [];
	const windows = [];
	const glazed = [];
	const add = async (into, part, at, get = piece) => {
		const turn = new Matrix3().getNormalMatrix(at);
		const flip = at.determinant() < 0;
		const box = new Box3();
		for (const [slot, prim] of (await get(part.mesh)).entries()) {
			const key = part.mats[slot] ?? 'none';
			if (!into.has(key)) into.set(key, { position: [], normal: [], uv: [], index: [] });
			const out = into.get(key);
			const first = out.position.length / 3;
			const v = new Vector3();
			for (let i = 0; i < prim.position.length / 3; i++) {
				v.fromArray(prim.position, i * 3).applyMatrix4(at);
				box.expandByPoint(v);
				out.position.push(v.x, v.y, v.z);
				v.fromArray(prim.normal ?? [0, 1, 0], prim.normal ? i * 3 : 0).applyMatrix3(turn).normalize();
				out.normal.push(v.x, v.y, v.z);
				out.uv.push(prim.uv?.[i * 2] ?? 0, prim.uv?.[i * 2 + 1] ?? 0);
			}
			const index = prim.index ?? Array.from({ length: prim.position.length / 3 }, (_, i) => i);
			for (let i = 0; i < index.length; i += 3) out.index.push(first + index[i], first + index[i + (flip ? 2 : 1)], first + index[i + (flip ? 1 : 2)]);
		}
		return box;
	};
	for (const part of house.parts) {
		if (UNDER.test(part.mesh)) continue;
		const at = new Matrix4().multiplyMatrices(root, placed(part));
		if (INSIDE.test(part.mesh)) {
			const kind = homely(part.mesh);
			if (!kind) {
				if (WIELDED.test(part.mesh) || PART.test(part.mesh)) continue;
				const own = new Map();
				const box = await add(own, part, at, small);
				if (box.getSize(new Vector3()).length() >= TRIFLE) trinkets.push({ mesh: part.mesh, own, box });
				continue;
			}
			// Its length is along whichever of its own x and z it is longer.
			const own = new Box3();
			for (const prim of await piece(part.mesh)) own.union(new Box3().setFromArray(prim.position));
			const size = own.getSize(new Vector3());
			const long = new Vector3(size.x >= size.z ? 1 : 0, 0, size.x >= size.z ? 0 : 1).transformDirection(at).setY(0).normalize();
			const mine = new Map();
			const whole = new Map();
			if (kind === 'shelf') await add(whole, part, at, small);
			goods.push({ kind, long, mesh: part.mesh, own: mine, whole, box: await add(mine, part, at, good) });
			continue;
		}
		if (PANE.test(part.mesh)) windows.push(await add(new Map(), part, at));
		if (/Window_Pane/.test(part.mesh)) glazed.push({ mesh: part.mesh, box: windows.at(-1).clone() });
		if (FITTED.test(part.mesh)) {
			const all = (await piece(part.mesh)).flatMap((prim) => Array.from({ length: Math.ceil(prim.position.length / 30) }, (_, i) => new Vector3().fromArray(prim.position, i * 30).applyMatrix4(at)));
			if (all.filter(against).length * 2 < all.length) continue;
			const own = new Map();
			fitted.push({ own, box: await add(own, part, at), mesh: part.mesh });
			continue;
		}
		if (LEAF.test(part.mesh)) {
			const own = new Map();
			leaves.push({ own, at, mesh: part.mesh, box: await add(own, part, at) });
		}
		else if (STEPS.test(part.mesh)) {
			const own = new Map();
			loose.push({ own, box: await add(own, part, at) });
		} else {
			const box = await add(by, part, at);
			if (DOORWAY.test(part.mesh)) frames.push(box);
		}
	}
	const lo = [Infinity, Infinity, Infinity];
	const hi = [-Infinity, -Infinity, -Infinity];
	for (const { position } of by.values()) for (let i = 0; i < position.length; i++) [lo[i % 3], hi[i % 3]] = [Math.min(lo[i % 3], position[i]), Math.max(hi[i % 3], position[i])];
	if (house.prop) {
		const middle = new Vector3((lo[0] + hi[0]) / 2, lo[1], (lo[2] + hi[2]) / 2);
		for (const g of by.values()) for (let i = 0; i < g.position.length; i++) g.position[i] -= middle.getComponent(i % 3);
		const doc = await made(name, by);
		const drawn = await atlas(doc);
		await doc.transform(meshopt({ encoder: MeshoptEncoder, level: 'medium', quantizePosition: 16 }));
		mkdirSync(PROPS, { recursive: true });
		const file = join(PROPS, `${name.replace(/^SM_/, '').toLowerCase()}.glb`);
		await io.write(file, doc);
		console.log(`${name}: ${drawn} triangles, ${(hi[0] - lo[0]).toFixed(2)} x ${(hi[2] - lo[2]).toFixed(2)} x ${(hi[1] - lo[1]).toFixed(2)} m, ${(statSync(file).size / 1024).toFixed(0)} KB`);
		continue;
	}
	// Its floor is where the doors to it stand, or for a shed with none where its posts do.
	const bottoms = leaves.map(({ box }) => box.min.y).sort((a, b) => a - b);
	const low = bottoms.filter((y) => y <= bottoms[0] + 0.5);
	const floor = low.length ? low[Math.floor(low.length / 2)] : lo[1];
	const middle = new Vector3((lo[0] + hi[0]) / 2, floor, (lo[2] + hi[2]) / 2);
	const shift = (g) => {
		for (let i = 0; i < g.position.length; i++) g.position[i] = (g.position[i] - middle.getComponent(i % 3)) * SCALE;
	};
	const move = (box) => {
		box.min.sub(middle).multiplyScalar(SCALE);
		box.max.sub(middle).multiplyScalar(SCALE);
	};
	for (const g of by.values()) shift(g);
	for (const { own, whole, box } of [...loose, ...leaves, ...fitted, ...goods, ...trinkets]) {
		for (const g of [...own.values(), ...(whole?.values() ?? [])]) shift(g);
		move(box);
	}
	for (const box of [...frames, ...windows, ...glazed.map((g) => g.box)]) move(box);
	const { boxes, inside, walled, reached } = footprint(by);
	// Each door's leaf or frame marks a doorway: the gap through the wall beside or under it that is wide enough to go through.
	const openings = [];
	for (const box of [...leaves.map((l) => l.box), ...frames]) {
		if (box.min.y > 0.6) continue;
		const c = box.getCenter(new Vector3());
		const along = box.max.x - box.min.x > box.max.z - box.min.z ? new Vector3(1, 0, 0) : new Vector3(0, 0, 1);
		const n = new Vector3(along.z, 0, along.x);
		const clear = (o) => [-0.5, -0.4, -0.3, -0.2, -0.1, 0, 0.1, 0.2, 0.3, 0.4, 0.5].every((t) => !walled(c.x + along.x * o + n.x * t, c.z + along.z * o + n.z * t));
		const runs = [];
		for (let o = -1.6; o <= 1.6; o += 0.05) {
			const last = runs.at(-1);
			if (!clear(o)) continue;
			if (last && o - last[1] < 0.06) last[1] = o;
			else runs.push([o, o]);
		}
		const run = runs.filter(([a, b]) => b - a >= WIDEST[0]).sort((p, q) => Math.abs((p[0] + p[1]) / 2) - Math.abs((q[0] + q[1]) / 2))[0];
		if (!run) continue;
		const at = c.clone().addScaledVector(along, (run[0] + run[1]) / 2);
		if (openings.some((o) => o.at.distanceTo(at) < 0.6)) continue;
		openings.push({ at, along, n, wide: Math.min(run[1] - run[0], WIDEST[1]), shut: run[0] <= 0 && run[1] >= 0 && leaves.some((l) => l.box === box) });
	}
	const hinged = (at) => new Vector3().setFromMatrixPosition(at).sub(middle).multiplyScalar(SCALE);
	// One the template left standing open is hung at the side of a way out of the house.
	const beside = openings.filter((o) => inside(o.at.x + o.n.x, o.at.z + o.n.z) !== inside(o.at.x - o.n.x, o.at.z - o.n.z));
	const ajar = new Set(leaves.filter(({ at }) => beside.some((o) => !o.shut && Math.abs(Math.hypot(hinged(at).x - o.at.x, hinged(at).z - o.at.z) - o.wide / 2) < AJAR)).map((l) => l.box));
	const shuts = (box) => ajar.has(box) || openings.some((o) => o.shut && box.containsPoint(o.at.clone().setY(box.getCenter(new Vector3()).y)));
	// Its own steps stay where they are within it, and go where they lead out of it: it is given its own. A door that shuts a doorway is left open.
	// What is fitted to a door goes with it.
	const gone = leaves.filter((l) => shuts(l.box)).map((l) => l.box.clone().expandByScalar(0.25));
	const hinges = existsSync(LEAVES) ? JSON.parse(readFileSync(LEAVES, 'utf8')) : {};
	hinges[name.replace(/^BP_/, '').toLowerCase()] = leaves.filter((l) => shuts(l.box)).map(({ at, mesh }) => {
		const hinge = hinged(at);
		const along = new Vector3(1, 0, 0).transformDirection(at);
		const size = new Vector3().setFromMatrixScale(at);
		return [mesh.split(/[./]/).pop().slice(-1), round(hinge.x), round(hinge.y), round(hinge.z), round(Math.atan2(-along.z, along.x)), at.determinant() < 0 ? -1 : 1, round(size.x * SCALE), round(size.y * SCALE)];
	});
	writeFileSync(LEAVES, `${JSON.stringify(hinges, null, '\t')}\n`);
	for (const { own, box } of [...loose, ...leaves, ...fitted]) {
		const c = box.getCenter(new Vector3());
		if (leaves.some((l) => l.box === box) ? shuts(box) : fitted.some((f) => f.box === box) ? gone.some((g) => g.intersectsBox(box)) : !inside(c.x, c.z)) continue;
		gather(by, own);
	}
	const keep = (file, of) => writeFileSync(file, `${JSON.stringify({ ...(existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {}), [name.replace(/^BP_/, '').toLowerCase()]: of })}\n`);
	const lit = glazing([...glazed, ...fitted.filter((f) => !gone.some((g) => g.intersectsBox(f.box)))], inside, by);
	keep(WINDOWS, lit.map(({ boards, ...one }) => one));
	if (lit.length) keep(SHUTS, lit.flatMap(({ boards }) => boards));
	const [x0, z0] = [(lo[0] - middle.x) * SCALE - 3, (lo[2] - middle.z) * SCALE - 3];
	const [nx, nz] = [Math.ceil(((hi[0] - lo[0]) * SCALE + 6) / GRAIN), Math.ceil(((hi[2] - lo[2]) * SCALE + 6) / GRAIN)];
	const was = upto(stand(by, x0, z0, nx, nz), 0.6);
	const height = (x, z) => was[Math.floor((z - z0) / GRAIN) * nx + Math.floor((x - x0) / GRAIN)] ?? -Infinity;
	// How high the way through a doorway is: up to the lowest of the house over it.
	const lintels = [];
	for (const { position, index } of by.values())
		for (let t = 0; t < index.length; t += 3) {
			const [a, b, cc] = [0, 1, 2].map((k) => new Vector3().fromArray(position, index[t + k] * 3));
			if (Math.max(a.y, b.y, cc.y) < 1.2 || Math.min(a.y, b.y, cc.y) > 4) continue;
			const k = Math.ceil(Math.max(a.distanceTo(b), b.distanceTo(cc), cc.distanceTo(a)) / 0.05) + 1;
			for (let i = 0; i <= k; i++) for (let j = 0; j <= k - i; j++) lintels.push(new Vector3().copy(a).multiplyScalar(1 - (i + j) / k).addScaledVector(b, i / k).addScaledVector(cc, j / k));
		}
	const head = (c, n, across, wide, sill) => {
		let low = 4;
		for (const p of lintels) {
			const [d, side] = [(p.x - c.x) * n.x + (p.z - c.z) * n.z, (p.x - c.x) * across.x + (p.z - c.z) * across.z];
			if (Math.abs(d) < 0.3 && Math.abs(side) < Math.min(wide / 2 - 0.1, 0.45) && p.y > sill + 1.2) low = Math.min(low, p.y);
		}
		return low - sill;
	};
	// Those that lead out: with the outside nearer on one side of it than the other.
	const doors = [];
	const shut = openings.flatMap(({ at, along, n, wide }) => {
		const all = [];
		for (let o = -wide / 2 - 0.1; o <= wide / 2 + 0.1; o += CELL / 2) for (let t = -0.6; t <= 0.6; t += CELL / 2) all.push([at.x + along.x * o + n.x * t, at.z + along.z * o + n.z * t]);
		return all;
	});
	const outside = reached(shut);
	for (const { at: c, n, wide } of openings) {
		const out = (k) => {
			for (let t = 0.7; t <= REACH; t += 0.05) if (outside(c.x + n.x * k * t, c.z + n.z * k * t)) return t;
			return Infinity;
		};
		// Within its walls on one side is in; within on both, as in a porch, out is where the outside is nearer.
		const [front, back] = [inside(c.x + n.x * 0.7, c.z + n.z * 0.7), inside(c.x - n.x * 0.7, c.z - n.z * 0.7)];
		if (!front && !back) continue;
		if (front !== back) {
			if (front) n.negate();
		} else {
			// Out of a porch is a clear way out past no wall.
			const clear = (k) =>
				Math.min(
					...[-0.3, 0, 0.3].map((side) => {
						for (let t = 0.6; t <= REACH; t += 0.05) {
							const [x, z] = [c.x + n.x * k * t + n.z * side, c.z + n.z * k * t - n.x * side];
							if (walled(x, z)) return Infinity;
							if (!inside(x, z)) return t;
						}
						return Infinity;
					}),
				);
			const [ahead, behind] = [Math.max(out(1), clear(1)), Math.max(out(-1), clear(-1))];
			if (ahead === behind) continue;
			if (behind < ahead) n.negate();
		}
		const across = new Vector3(n.z, 0, -n.x);
		const within = (d) => [-0.3, -0.15, 0, 0.15, 0.3].map((k) => height(c.x - n.x * d + across.x * k * wide, c.z - n.z * d + across.z * k * wide)).filter((h) => h < 0.6 && h > STAIR);
		// Where it has no floor of its own the stone under it is one, if it is within; a door to nothing goes nowhere.
		const floors = [0.3, 0.6, 0.9, 1.2].map(within).find((all) => all.length) ?? (inside(c.x - n.x * 0.6, c.z - n.z * 0.6) ? [0] : null);
		if (!floors) continue;
		const sill = Math.max(...floors);
		// The stair starts where what is before the door, its walls or a floor as high as its sill, gives out.
		let t = 0;
		while ((inside(c.x + n.x * t, c.z + n.z * t) || height(c.x + n.x * t, c.z + n.z * t) >= sill - RISE) && t < 8) t += 0.05;
		doors.push({ c, n, across, wide, sill, from: t + LIP, head: head(c, n, across, wide, sill) });
	}
	// What stands loose in the way out of a door, as a post, is taken away whole.
	const inway = (p) =>
		doors.some(({ c, n, across, wide, sill, from }) => {
			const [t, side] = [(p.x - c.x) * n.x + (p.z - c.z) * n.z, (p.x - c.x) * across.x + (p.z - c.z) * across.z];
			return t > 0.35 && t < from + 0.3 && Math.abs(side) < wide / 2 + 0.3 && p.y > sill + 0.1 && p.y < sill + 2.2;
		});
	for (const g of by.values()) {
		const up = Array.from({ length: g.position.length / 3 }, (_, i) => i);
		const root = (i) => {
			while (up[i] !== i) i = up[i] = up[up[i]];
			return i;
		};
		for (let t = 0; t < g.index.length; t += 3) for (const k of [1, 2]) up[root(g.index[t + k])] = root(g.index[t]);
		const lo = new Map(), hi = new Map(), hit = new Set();
		for (let i = 0; i < up.length; i++) {
			const [k, p] = [root(i), new Vector3().fromArray(g.position, i * 3)];
			lo.set(k, (lo.get(k) ?? p.clone()).min(p));
			hi.set(k, (hi.get(k) ?? p.clone()).max(p));
		}
		for (let t = 0; t < g.index.length; t += 3) {
			const [a, b, cc] = [0, 1, 2].map((k) => new Vector3().fromArray(g.position, g.index[t + k] * 3));
			const at = [[1 / 3, 1 / 3], [0.5, 0], [0, 0.5], [0.5, 0.5], [0.25, 0], [0.75, 0], [0, 0.25], [0, 0.75]].map(([u, v]) => a.clone().multiplyScalar(1 - u - v).addScaledVector(b, u).addScaledVector(cc, v));
			if (at.some(inway)) hit.add(root(g.index[t]));
		}
		const gone = new Set([...hit].filter((k) => hi.get(k).clone().sub(lo.get(k)).length() < 5));
		if (!gone.size) continue;
		const kept = [];
		for (let t = 0; t < g.index.length; t += 3) if (!gone.has(root(g.index[t]))) kept.push(g.index[t], g.index[t + 1], g.index[t + 2]);
		g.index = kept;
	}
	// What stands in a shed without a door, or walls, stands on the ground.
	const ground = doors.length ? Math.min(0, ...doors.map((d) => d.sill)) : SKIRT.plinth + 0.15;
	const stone = { position: [], normal: [], uv: [], index: [] };
	// The stone goes under all it shuts in, and under what of its floor is open to the air.
	const holds = Uint8Array.from(was, (h, k) => +(inside(x0 + ((k % nx) + 0.5) * GRAIN, z0 + (Math.floor(k / nx) + 0.5) * GRAIN) || (h > ground - 0.4 && h < 0.15)));
	// A square more all round, grown before it is cut into boxes, so that no two of their tops lie over each other.
	const under = holds.map((_, k) => {
		const [i, j] = [k % nx, Math.floor(k / nx)];
		for (let v = Math.max(0, j - 1); v <= Math.min(nz - 1, j + 1); v++) for (let u = Math.max(0, i - 1); u <= Math.min(nx - 1, i + 1); u++) if (holds[v * nx + u]) return 1;
		return 0;
	});
	for (const [x, z, w, d] of merged(under, nx, nz)) {
		const [xa, za] = [x0 + x * GRAIN, z0 + z * GRAIN];
		block(stone, [xa, xa + w * GRAIN], [za, za + d * GRAIN], ground - SUNK, true);
	}
	for (const { c, n, across, wide, sill, from } of doors)
		for (let k = 0; sill - k * RISE >= STAIR; k++) {
			// Its sill is laid on out to the stair, over the wall's foot.
			const [a, b] = k ? [from + (k - 1) * TREAD, from + k * TREAD] : [-0.15, from];
			const half = wide / 2 + 0.2;
			const xs = [c.x + n.x * a + across.x * half, c.x + n.x * b - across.x * half].sort((p, q) => p - q);
			const zs = [c.z + n.z * a + across.z * half, c.z + n.z * b - across.z * half].sort((p, q) => p - q);
			block(stone, xs, zs, sill - k * RISE - (k ? 0 : LAID), true);
		}
	if (!by.has(STONE)) by.set(STONE, { position: [], normal: [], uv: [], index: [] });
	const into = by.get(STONE);
	const first = into.position.length / 3;
	into.position.push(...stone.position);
	into.normal.push(...stone.normal);
	into.uv.push(...stone.uv);
	into.index.push(...stone.index.map((i) => i + first));
	// What was set on a piece the dungeon has its like of goes with that, and on its bed or shelf, which have their own, goes; what stands on the floor or the house, or hangs, stays, and is stood on.
	const set = (t, box) => {
		const c = t.box.getCenter(new Vector3());
		return c.x > box.min.x - 0.05 && c.x < box.max.x + 0.05 && c.z > box.min.z - 0.05 && c.z < box.max.z + 0.05 && Math.abs(t.box.min.y - box.max.y) < 0.12 && box.min.y < t.box.min.y - 0.1;
	};
	// Each small thing at its own size, standing where it stood; and one of two the template set in the same place, only once.
	for (const t of trinkets) {
		const most = TRUE_SIZE.find(([name]) => name.test(t.mesh))?.[1];
		const size = t.box.getSize(new Vector3());
		const k = most ? Math.min(1, most / Math.max(size.x, size.y, size.z)) : 1;
		if (k === 1) continue;
		const foot = new Vector3((t.box.min.x + t.box.max.x) / 2, t.box.min.y, (t.box.min.z + t.box.max.z) / 2);
		for (const g of t.own.values()) for (let i = 0; i < g.position.length; i += 3) for (let a = 0; a < 3; a++) g.position[i + a] = foot.getComponent(a) + (g.position[i + a] - foot.getComponent(a)) * k;
		t.box.min.sub(foot).multiplyScalar(k).add(foot);
		t.box.max.sub(foot).multiplyScalar(k).add(foot);
	}
	for (let i = trinkets.length - 1; i >= 0; i--) {
		const [a, c] = [trinkets[i], trinkets[i].box.getCenter(new Vector3())];
		if (trinkets.slice(0, i).some((b) => b.mesh === a.mesh && b.box.getCenter(new Vector3()).distanceTo(c) < 0.02)) trinkets.splice(i, 1);
	}
	// A shelf that holds what the template set on it, as an inn's bottles and mugs behind its bar, is kept as it is, with them, and not given the dungeon's books.
	const loaded = (g) => trinkets.some((t) => {
		const c = t.box.getCenter(new Vector3());
		return g.box.containsPoint(c) && t.box.min.y > g.box.min.y + 0.1;
	});
	for (const g of goods.filter((g) => g.kind === 'shelf' && loaded(g))) {
		goods.splice(goods.indexOf(g), 1);
		trinkets.push({ mesh: g.mesh, own: g.whole, box: g.box });
	}
	// What a thing stands on of the house itself, as a bar, or of a shelf kept: a face just under its foot.
	const shelves = new Map();
	for (const t of trinkets) if (homely(t.mesh) === 'shelf') gather(shelves, t.own, '#shelf');
	const look = sights(new Map([...by, ...shelves]));
	const down = new Vector3(0, -1, 0);
	const housed = (t) => {
		const c = t.box.getCenter(new Vector3());
		return [[0, 0], [-0.3, 0], [0.3, 0], [0, -0.3], [0, 0.3]].some(([u, v]) => {
			const met = look(new Vector3(c.x + u * (t.box.max.x - t.box.min.x), t.box.min.y + 0.05, c.z + v * (t.box.max.z - t.box.min.z)), down);
			return met > 0 && met < 0.2;
		});
	};
	// Or hangs on a wall of it, as a sconce: a face just beside it.
	const hung = (t) => {
		const c = t.box.getCenter(new Vector3());
		const half = t.box.getSize(new Vector3()).multiplyScalar(0.5);
		return [[1, 0, half.x], [-1, 0, half.x], [0, 1, half.z], [0, -1, half.z]].some(([x, z, h]) => {
			const met = look(c, new Vector3(x, 0, z));
			return met > 0 && met < h + 0.1;
		});
	};
	for (const t of trinkets.sort((a, b) => a.box.min.y - b.box.min.y)) {
		const c = t.box.getCenter(new Vector3());
		const on = goods.find((g) => set(t, g.box));
		const over = on ? null : trinkets.find((o) => o.placed && o !== t && set(t, o.box));
		t.placed = true;
		if ([c, t.box.min, t.box.max].some((p) => inway(p.clone().setY(c.y)))) t.gone = true;
		else if (on) [t.on, t.gone] = [on, !CARRIES.test(on.kind)];
		else if (over) [t.on, t.gone] = [over.on, over.gone];
		else t.gone = !(t.box.min.y < 0.2 || HANGS.test(t.mesh) || housed(t) || hung(t));
	}
	const firm = new Map();
	for (const t of trinkets) if (!t.gone && !t.on) gather(firm, t.own, '#firm');
	const apart = unfight(by);
	const stood = stand(new Map([...by, ...firm]), x0, z0, nx, nz);
	const { walls, levels } = storeys(by, stood, x0, z0, nx, nz, inside);
	walls.push(...(SLOTS[name] ?? []));
	// Over the highest storey is only its roof.
	const kept = standing(stood).map((all) => all.filter((h) => h < levels.at(-1) + BODY));

	const called = name.replace(/^BP_/, '').toLowerCase();
	const lights = new Map(by);
	const plants = ivy(name, lights, doors, windows, ground, inside);
	for (const p of plants) p.sprays = p.sprays.filter(([x, y, z]) => !lit.some((w) => veiled(w, x - w.at[0], y - w.at[1], z - w.at[2])));
	mkdirSync(CLIMBS, { recursive: true });
	writeFileSync(join(CLIMBS, `${called}.json`), `${JSON.stringify(plants)}\n`);
	by.set(SKIRT.key, skirt(under, nx, nz, x0, z0, ground - SKIRT.plinth));
	const { before, after, drawn, file } = await drawing(name, called, by, BUDGET, lights, ROUGHEST, { sides: finer(by), near: true });
	const [x, z] = [0, 1].map((k) => [Math.min(...boxes.map((b) => b[k] - b[k + 2] / 2)), Math.max(...boxes.map((b) => b[k] + b[k + 2] / 2))]);
	// What is within it where the template had its like, but none of it in the way out of a door.
	const sees = opens(lights);
	const rests = (px, pz, y) =>
		[-0.2, 0, 0.2].some((du) =>
			[-0.2, 0, 0.2].some((dv) => {
				const below = (stood[Math.floor((pz + dv - z0) / GRAIN) * nx + Math.floor((px + du - x0) / GRAIN)] ?? []).filter((h) => h <= y + 0.05);
				return below.length > 0 && y - Math.max(...below) < 0.15;
			}),
		);
	const hub = [(x[0] + x[1]) / 2, (z[0] + z[1]) / 2];
	const furnished = [];
	for (const g of goods) {
		const { kind, long, box } = g;
		const c = box.getCenter(new Vector3());
		if ([c, box.min, box.max].some((p) => inway(p.clone().setY(c.y)))) continue;
		// What stood on what the dungeon has no like of goes with it.
		if (kind !== 'jug' && box.min.y > 0.2 && !rests(c.x, c.z, box.min.y)) continue;
		let yaw = Math.atan2(-long.z, long.x);
		const [ix, iz] = [hub[0] - c.x, hub[1] - c.z];
		if (FACED.test(kind) && Math.sin(yaw) * ix + Math.cos(yaw) * iz < 0) yaw += Math.PI;
		if (kind === 'bed' && Math.cos(yaw) * ix - Math.sin(yaw) * iz < 0) yaw += Math.PI;
		g.at = furnished.push([kind, round(c.x), round(box.min.y), round(c.z), round(Math.atan2(Math.sin(yaw), Math.cos(yaw))), round(sees(c.clone().setY(box.min.y + 0.5)))]) - 1;
	}
	// The rest of what is within, each thing apart, saying what it was set on, where and how far across it is, for the game to set it on what stands there now.
	const within = new Map();
	const tags = new Map();
	const sides = new Map();
	const listed = new Map();
	trinkets
		.filter((t) => !t.gone && (!t.on || t.on.at !== undefined))
		.forEach((t, k) => {
			const c = t.box.getCenter(new Vector3());
			const across = t.box.getSize(new Vector3());
			for (const [key, g] of t.own) {
				within.set(`${key}#${k}`, g);
				const half = round(Math.max(across.x, across.z) / 2);
				const tag = { id: numbered(`${t.mesh}@${round(c.x)},${round(t.box.min.y)},${round(c.z)}`), name: t.mesh.split(/[./]/).pop(), x: round(c.x), y: round(t.box.min.y), z: round(c.z), half, high: round(across.y), ...(t.on && { on: t.on.at, top: round(t.on.box.max.y) }) };
				tags.set(`${key}#${k}`, tag);
				listed.set(tag.id, [tag.id, tag.name, tag.x, tag.y, tag.z, tag.half, tag.high, round(across.x), round(across.z), tag.on ?? -1, tag.top ?? 0]);
				sides.set(key, Math.max(sides.get(key) ?? 0, across.length()));
			}
		});
	for (const [key, long] of sides) sides.set(key, Math.min(FINE.most, Math.max(FINE.least, 2 ** Math.ceil(Math.log2(long / TEXEL)))));
	const inner = within.size ? await drawing(name, `${called}_within`, within, FURNISHED, lights, FINE.rough, { tags, sides }) : null;
	plans[called] = {
		x: round((x[0] + x[1]) / 2),
		z: round((z[0] + z[1]) / 2),
		w: round(x[1] - x[0]),
		d: round(z[1] - z[0]),
		high: round((hi[1] - floor) * SCALE),
		ground: round(ground),
		levels: levels.map(round),
		boxes: boxes.map((b) => b.map(round)),
		doors: doors.map(({ c, n, wide, sill, head }) => [round(c.x), round(c.z), n.x, n.z, round(wide), round(sill), round(head)]),
		goods: furnished,
		within: !!inner,
		things: inner ? [...listed.values()] : [],
	};
	writeFileSync(PLANS, `${JSON.stringify(plans, null, '\t')}\n`);
	const deep = Math.max(1, ...kept.map((all) => all.length));
	const data = Buffer.alloc(nx * nz * deep, 255);
	kept.forEach((all, k) => all.forEach((h, l) => (data[l * nx * nz + k] = Math.round(((h - STOOD[0]) / (STOOD[1] - STOOD[0])) * 254))));
	mkdirSync(STANDS, { recursive: true });
	writeFileSync(join(STANDS, `${called}.json`), `${JSON.stringify({ x: round(x0), z: round(z0), cell: GRAIN, nx, nz, deep, low: STOOD[0], high: STOOD[1], data: data.toString('base64'), walls: jambs(walls.map((b) => b.map(round)), plans[called].doors, CLEAR.includes(called) ? [] : gaps[called]).map((b) => b.map(round)), indoors: Buffer.from(Uint8Array.from({ length: nx * nz }, (_, k) => +inside(x0 + ((k % nx) + 0.5) * GRAIN, z0 + (Math.floor(k / nx) + 0.5) * GRAIN))).toString('base64') })}\n`);
	console.log(`${name}: ${before} -> ${after} -> ${drawn} triangles, ${apart} lifted, ${by.size} materials, ${(hi[0] - lo[0]).toFixed(1)} x ${(hi[2] - lo[2]).toFixed(1)} x ${(hi[1] - lo[1]).toFixed(1)} m, ${(statSync(file).size / 1024).toFixed(0)} KB; ${furnished.length} furnished, ${plants.reduce((n, p) => n + p.sprays.length, 0)} sprays of ivy${inner ? `; within ${inner.before} -> ${inner.drawn} triangles, ${(statSync(inner.file).size / 1024).toFixed(0)} KB` : ''}`);
}
