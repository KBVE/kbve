import { Vector3 } from 'three';
import { entered } from '../entered';
import PLANS from '../houses.json';
import { catalogue, takes } from '../catalogue';
import { furnished, goods } from '../household';
import { putId } from '../ledger';
import type { Ref } from '../pack';
import { PEAKS } from '../relief';
import { SETS } from '../trinkets';
import { BARROWS, GATES, HAMLET, TARN, floor, footing, founded, replant, road, type Stand } from '../valley';
import { Walker } from '../walker';
import { everywhere, packed, valley } from './ground';

const STANDS = import.meta.glob<{ default: Stand }>('../stands/*.json', { eager: true });
const HZ = 30;
/** How long each walk is, in seconds, and how often it turns. */
const LONG = 12;
const TURNS = 1.5;

/** Walks the game's own feet take, for the server's to be held to: where from, which way each tick, when they leap, and where they were every tenth. */
function walks(): string {
	let own = 7;
	const dice = () => (own = (Math.imul(own, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	const starts: [string, number, number, number][] = [];
	for (let i = 0; i < 12; i++) {
		const z = -180 + i * 32;
		starts.push([`road ${i}`, road(z), z, dice() * 6.28]);
	}
	for (let i = 0; i < 20; i++) starts.push([`wild ${i}`, (dice() - 0.5) * 240, (dice() - 0.5) * 300, dice() * 6.28]);
	// Over the pass, about the second valley and up the mountains' sides.
	for (let i = 0; i < 10; i++) {
		const z = -230 - i * 52;
		starts.push([`far road ${i}`, road(z), z, dice() * 6.28]);
	}
	for (const [i, way] of [0, 1.6, 3.1, 4.7].entries()) starts.push([`tarn ${i}`, TARN.x - Math.sin(way) * 24, TARN.z - Math.cos(way) * 30, way]);
	for (const { id, x, z } of PEAKS) if (Math.max(Math.abs(x), Math.abs(z)) < 700) starts.push([`peak ${id}`, x * 0.7, z * 0.7, Math.atan2(x, z)]);
	BARROWS.forEach((b, i) => starts.push([`barrow ${i}`, b.x + b.dx * 8, b.z + b.dz * 8, Math.atan2(-b.dx, -b.dz)], [`mound ${i}`, b.x - b.dx * 9, b.z - b.dz * 9, Math.atan2(b.dx, b.dz)]));
	// In at each door, straight on.
	HAMLET.forEach(({ house, x, z, yaw }) =>
		(PLANS[house].doors as number[][]).forEach(([u, v, du, dv], i) => {
			const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
			const [wx, wz] = [du * c + dv * s, -du * s + dv * c];
			starts.push([`${house} door ${i}`, x + u * c + v * s + wx * 4, z - u * s + v * c + wz * 4, Math.atan2(-wx, -wz)]);
		}),
	);
	// The tick of each turn that one who leaps does so on.
	const leaps = starts.filter(([name]) => /^road|door 0/.test(name)).map(([name, ...rest]): [...(typeof starts)[number], number] => [`${name} leaping`, ...rest, 20]);
	return JSON.stringify(
		[...starts, ...leaps].map(([name, x, z, toward, leap]) => {
			const at = new Vector3(x, 0, z);
			footing.collide(at, 0.3, footing.ground(at, 0.3, 0));
			const feet = new Walker(at.x, at.z, footing);
			feet.y = footing.ground(feet, 0.3, 0);
			const from = [feet.x, feet.y, feet.z];
			const [ways, trail]: [number[], number[][]] = [[], []];
			let way = toward;
			for (let t = 0; t < LONG * HZ; t++) {
				if (t && t % (TURNS * HZ) === 0 && !/door|barrow|mound/.test(name)) way += (dice() - 0.5) * 2.4;
				if (t % (TURNS * HZ) === 0) ways.push(way);
				if (t % (TURNS * HZ) === leap) feet.jump();
				for (let k = 0; k < 4; k++) feet.step(1 / HZ / 4, Math.sin(way), Math.cos(way));
				if (t % 10 === 9) trail.push([feet.x, feet.y, feet.z].map((v) => Math.round(v * 1000) / 1000));
			}
			return { name, from, ways, every: TURNS * HZ, leap, trail };
		}),
	);
}

/** What may be taken in each house and put down where, in the valley's metres, for the zone to hold players to. */
export function houses(): string {
	const cm = (n: number) => Math.round(n * 100) / 100;
	const all = [...catalogue().values()].map((stocked) => {
		const { x, z, yaw } = HAMLET[stocked.at];
		const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
		const at = (u: number, y: number, v: number) => [x + u * c + v * s, floor(stocked.at) + y, z - u * s + v * c].map(cm);
		const things = [...stocked.things.values()].filter((t) => t.ref).map(({ id, min, max, ref }) => [id, { at: at((min[0] + max[0]) / 2, min[1], (min[2] + max[2]) / 2), ref }]);
		const slots = stocked.slots.map((p) => ({ id: putId(p), into: p.into, slot: p.slot, at: at(p.x, p.y, p.z), refs: (Object.keys(SETS) as Ref[]).filter((ref) => takes(stocked, p.into, p.slot, ref)) }));
		return `${JSON.stringify(stocked.key)}: ${JSON.stringify({ things: Object.fromEntries(things), slots })}`;
	});
	return `{\n${all.join(',\n')}\n}\n`;
}

/** Where the barrows' doors are, for the zone to hold players to. */
export const gates = (): string => `${JSON.stringify(GATES.map(({ x, z }) => [x, z]))}\n`;

/** What each house covers, by its middle, its turn and how wide and deep that is, and how high its ground floor is: for the zone to have whoever comes in within one on that. */
export const steads = (): string => HAMLET.map(({ block: { x, z, yaw, w, d } }, i) => `${[x, z, yaw, w, d, floor(i)].map((v) => v.toFixed(3)).join(' ')}\n`).join('');

/** Where the page has those begin who were 0.8 m apart in the merchants' house, without a height, in the strip under its floor and on that: for the zone to have them there too. */
function begun(): string {
	const i = HAMLET.findIndex(({ house }) => house === 'merchants_house_half_timber_a');
	const { x, z, yaw, w, d } = HAMLET[i].block;
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const all: number[][] = [];
	for (const up of [undefined, -1.11, 0])
		for (let u = 0.1 - w / 2; u < w / 2; u += 0.8)
			for (let v = 0.1 - d / 2; v < d / 2; v += 0.8) {
				const at = { x: x + u * c + v * n, z: z - u * n + v * c };
				const to = entered(at, up === undefined ? undefined : floor(i) + up);
				all.push([at.x, up === undefined ? 0 : floor(i) + up, at.z, to.x, to.y, to.z]);
			}
	return all.map((one) => `${one.map((v) => v.toFixed(3)).join(' ')}\n`).join('');
}

export function baked(): { valley: Uint8Array; walks: string; houses: string; gates: string; steads: string; begun: string } {
	const plans = Object.fromEntries(Object.entries(STANDS).map(([path, { default: plan }]) => [path.slice(path.lastIndexOf('/') + 1, -5), plan]));
	HAMLET.forEach(({ house }, i) => founded(i, furnished(plans[house], goods(PLANS[house]))));
	replant(everywhere());
	return { valley: packed(valley(plans)), walks: walks(), houses: houses(), gates: gates(), steads: steads(), begun: begun() };
}
