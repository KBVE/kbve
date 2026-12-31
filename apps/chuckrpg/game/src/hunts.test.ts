import { readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { it } from 'vitest';
import * as horse from './horse';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { rig } from './rig.fixture';
import * as search from './search';
import { HAMLET, footing, founded, ground, type Stand } from './valley';
import * as wolves from './wolf';

const { clear, clearance } = horse;
/** Run by hand: `RATE=60 pnpm exec vitest run src/hunts.test.ts`. An older horse.ts needs `unknown` put into it. */
const RATE = Number(process.env.RATE);
type Any = Record<string, any>;
const [H, Q, W] = [horse as Any, search as Any, wolves as Any];
/** The page's version of who finds a way: at once before #666, a step at a time since, and with the ground learnt ahead in the mend. */
const which = !W.REROUTES ? 'at-once' : H.learns ? 'learns' : 'steps';
const [LONG, SEEDS] = [30, 24];
/** The great house, a medium and a large one, and the smithy. */
const HOUSES = [4, 7, 9, 2];
const [FEET, PACE] = [0.35, 4];

/** The way a player goes round a house: 1.7 m off its walls, one corner after another. */
const about = ({ block: b }: (typeof HAMLET)[number]) =>
	[[1, 1], [1, -1], [-1, -1], [-1, 1]].map(([i, j]) => {
		const [u, v] = [i * (b.w / 2 + 1.7), j * (b.d / 2 + 1.7)];
		return { x: b.x + u * Math.cos(b.yaw) + v * Math.sin(b.yaw), z: b.z - u * Math.sin(b.yaw) + v * Math.cos(b.yaw) };
	});

/** What a player does who is put from side to side of each house, 11 s each. */
function jumps(at: number, rate: number): { x: number; z: number }[] {
	const { block: b } = HAMLET[at];
	return [[0, b.d / 2 + 2.5], [0, -b.d / 2 - 2.5], [b.w / 2 + 2.5, 0], [-b.w / 2 - 2.5, 0]].flatMap(([u, v]) => {
			const p = { x: b.x + u * Math.cos(b.yaw) + v * Math.sin(b.yaw), z: b.z - u * Math.sin(b.yaw) + v * Math.cos(b.yaw) };
			footing.collide(p as never, FEET);
			return Array.from({ length: 11 * rate }, () => p);
		});
}

/** One path for each house, walked beforehand, so that every version and wolf has the same. */
function walked(at: number, rate: number): { x: number; z: number }[] {
	const corners = about(HAMLET[at]);
	const [feet, out] = [{ ...corners[0] }, [] as { x: number; z: number }[]];
	let [n, stuck] = [1, 0];
	for (let k = 0; k < LONG * rate; k++) {
		const to = corners[n % 4];
		const far = Math.hypot(to.x - feet.x, to.z - feet.z);
		const was = { ...feet };
		[feet.x, feet.z] = [feet.x + ((to.x - feet.x) / far) * (PACE / rate), feet.z + ((to.z - feet.z) / far) * (PACE / rate)];
		footing.collide(feet as never, FEET);
		stuck = Math.hypot(feet.x - was.x, feet.z - was.z) < (0.3 * PACE) / rate ? stuck + 1 : 0;
		if (far < 0.4 || stuck > rate / 3) [n, stuck] = [n + 1, 0];
		out.push({ ...feet });
	}
	return out;
}

/** How often one that went by `goes` turned back by over 120 degrees from one half second to the next, and how many spells of 6 s took it over 6 m and got it under 1.5 m, as handy-master's run counts them. */
function counts(goes: { x: number; z: number }[], rate: number): [number, number] {
	const gap = (a: { x: number; z: number }, b: { x: number; z: number }) => Math.hypot(a.x - b.x, a.z - b.z);
	const half = goes.filter((_, k) => k % (rate / 2) === 0);
	let [back, fro] = [0, 0];
	for (let i = 2; i < half.length; i++) {
		const [a, b, c] = [half[i - 2], half[i - 1], half[i]];
		const [u, v] = [gap(a, b), gap(b, c)];
		if (u > 0.3 && v > 0.3 && ((b.x - a.x) * (c.x - b.x) + (b.z - a.z) * (c.z - b.z)) / (u * v) < -0.5) back++;
	}
	for (let i = 0; i + 12 < half.length; i++) {
		const w = half.slice(i, i + 13);
		if (w.slice(1).reduce((n, p, k) => n + gap(p, w[k]), 0) > 6 && gap(w[0], w[12]) < 1.5) fro++;
	}
	return [back, fro];
}

it.runIf(RATE)('counts how wolves hunt a player round a house', async () => {
	HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));
	const model = await rig('wolf');
	console.log('WHICH', which, HOUSES.map((h) => HAMLET[h].house).join(' '));
	for (const rate of [RATE]) for (const [how, path] of HOUSES.flatMap((at) => [[`jumps-${at}`, jumps(at, rate)], [`runs-${at}`, walked(at, rate)]] as const) as [string, { x: number; z: number }[]][])
		for (let seed = 1; seed <= SEEDS; seed++) for (const made of [false, true]) {
			if (!made) H.unknown();
			let s = (seed * 7919) >>> 0;
			const random = () => (s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32;
			for (let k = 0; k < 5; k++) random();
			const b = HAMLET[HOUSES.find((h) => how.endsWith(`-${h}`)) ?? HOUSES[0]].block;
			if (which === 'learns') {
				Q.turns.idle = H.learns(path[0]);
				for (let k = 0; k < 4 * rate; k++) Q.turns.frame();
			}
			const pack = [0, 1, 2].map((n) => {
				// Across the house from the player, or a little aside.
				const off = Math.atan2(b.x - path[0].x, b.z - path[0].z) + (random() - 0.5) * 1.6;
				let from = { x: b.x, z: b.z };
				for (let far = 4; far < 24; far += 0.5) if (clearance((from = { x: b.x + Math.sin(off) * far, z: b.z + Math.cos(off) * far })) > 0.8) break;
				const land = { ground: (x: number, z: number) => ground({ x, z }), clear, clearance, ...(W.REROUTES ? { round: new Q.Round(H.seekPath, W.REROUTES) } : { path: H.path }) };
				const w = new W.Wolf(model.body(), model.clips, { x: path[0].x, z: path[0].z }, (n / 3) * Math.PI * 2, land as never, random);
				[w.at.x, w.at.z] = [from.x, from.z];
				return w;
			});
			const prey = [{ at: new Vector3(), who: null }];
			prey[0].at.set(path[0].x, ground(path[0]), path[0].z);
			for (const w of pack) w.rouse(null);
			const goes = pack.map((w) => [{ x: w.at.x, z: w.at.z }]);
			const reached = pack.map(() => null as number | null);
			let [bites, legs, got, home] = [0, 0, 0, 0];
			for (let k = 0; k < path.length; k++) {
				Q.turns?.frame();
				prey[0].at.set(path[k].x, ground(path[k]), path[k].z);
				pack.forEach((w, n) => {
					if (w.update(1 / rate, prey)) bites++;
					// One that gave up the hunt is set on them again, as whoever is struck at would be.
					if (!w.hunting && !w.fallen) home++, w.begin('hunt');
					goes[n].push({ x: w.at.x, z: w.at.z });
					if (Math.hypot(w.at.x - path[k].x, w.at.z - path[k].z) < 3) reached[n] ??= k / rate;
				});
				if (how.startsWith('jumps') && (k + 1) % (11 * rate) === 0) legs++, (got += reached.reduce<number>((m, r) => m + (r === null ? 11 : r - (legs - 1) * 11), 0)), reached.fill(null);
			}
			const sums = goes.map((g) => counts(g, rate)).reduce(([a, c], [d, e]) => [a + d, c + e], [0, 0]);
			const first = how.startsWith('jumps') ? got / legs / 3 : reached.reduce<number>((n, r) => n + (r ?? LONG), 0) / 3;
			console.log('HUNT', which, rate, made ? 'made' : 'unmade', how, seed, sums[0], sums[1], first.toFixed(2), bites, (home / 3 / rate).toFixed(1));
		}
}, 3400_000);
