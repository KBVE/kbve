import { Matrix4, Mesh, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { Arm, GRIPPING } from './arms';
import { Foe, type Blade } from './foe';
import { DEN, HAUNT } from './den';
import { Fray, type Fighter } from './fray';
import { clear, clearance, path, seekPath, seekReach } from './horse';
import { swept } from './limbs';
import { rig } from './rig.fixture';
import { Round, Turns } from './search';
import { style } from './swing';
import { CHOKE, HANDLE, SLANT } from './sword';
import { HAMLET } from './valley';
import { REROUTES, Wolf, quarry } from './wolf';

const TICK = 1 / 60;

it.each(['ally', 'folk'] as const)('one of the %s with a sword lands most of their blows on a wolf that hunts them, and kills it', async (side) => {
	const [people, wolves] = await Promise.all([rig('character', 'fights'), rig('wolf')]);
	const own = people.body();
	const blade = new Mesh();
	new Arm(own, 'r', GRIPPING).hold(blade, HANDLE, SLANT);
	blade.position.y = -CHOKE;
	own.updateWorldMatrix(true, true);
	const held = new Matrix4().copy(own.getObjectByName('hand_r')!.matrixWorld).invert().multiply(blade.matrixWorld);
	let s = 7;
	const random = () => (s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32;

	let [blows, hits, killed] = [0, 0, 0];
	for (let k = 0; k < 4; k++) {
		const ally = new Foe(people.body(), people.clip('idle'), undefined, people.clip('walk'), style(people.clip));
		ally.hold({ mesh: new Mesh() }, held);
		ally.at.set(0, 0, 4);
		const wolf = new Wolf(wolves.body(), wolves.clips, { x: 0, z: 0 }, 0, { ground: () => 0, clear: () => true }, random);
		wolf.figure.rotation.y = (k * Math.PI) / 2;
		const fray = new Fray((e) => (e ? 'foe' : side), { sees: () => true, way: (_, __, a, b) => new Vector3(b.x - a.x, 0, b.z - a.z).normalize() }, random);
		let was = null as { edge: Blade; count: number; met: boolean } | null;
		for (let t = 0; t < 50 && !wolf.fallen; t += TICK) {
			wolf.update(TICK, [{ at: ally.at, who: 0 }]);
			fray.update(TICK, new Map([[0, ally as unknown as Fighter]]), { at: new Vector3(0, 0, 6), yaw: 0, dead: false }, new Map([[1, quarry(wolf)]]));
			ally.update(TICK, new Vector3(0, 1.6, 6));
			ally.figure.updateMatrixWorld(true);
			const edge = ally.edge();
			if (!edge) was = null;
			else if (!was || was.count !== ally.struck) {
				blows++;
				was = { edge, count: ally.struck, met: false };
			} else {
				const met = was.met ? null : swept(was.edge, edge, edge.r, wolf.limbs.map((l) => l.follow()));
				Object.assign(was, { edge, met: was.met || !!met });
				if (!met) continue;
				hits++;
				wolf.hit(new Vector3(0, 0, 1));
				wolf.cut(met.limb, 1);
			}
		}
		killed += +!!wolf.fallen;
	}
	expect(killed).toBe(4);
	expect(hits / blows).toBeGreaterThan(0.65);
});

it('a pack whose place is moved to the village walks there round all that stands between', async () => {
	const wolves = await rig('wolf');
	let [lost, still, longest] = [0, 0, 0];
	const all = new Turns();
	let round!: Round;
	const wolf = new Wolf(wolves.body(), wolves.clips, { ...DEN }, 0, { ground: () => 0, clear, clearance, round: (round = new Round(function* (a, b) { const way = yield* seekPath(a, b); lost += Number(!way); return way; }, REROUTES, all)) });
	wolf.at.set(DEN.x, 0, DEN.z + 2.5);
	wolf.keep(HAUNT);
	let most = 0;
	for (let t = 0; t < 110; t += 1 / 30) {
		const was = wolf.at.clone();
		all.frame();
		wolf.update(1 / 30, []);
		still = wolf.at.distanceTo(was) > 1e-3 ? 0 : still + 1;
		longest = Math.max(longest, round.seeks ? still : 0);
		most = Math.max(most, wolf.at.distanceTo(was));
	}
	expect(longest, 'frames it stood while it looked').toBeLessThan(4);
	expect(most).toBeLessThan(0.2);
	expect(lost, 'each is a search of all there is').toBeLessThan(4);
	expect(Math.hypot(wolf.at.x - HAUNT.x, wolf.at.z - HAUNT.z)).toBeLessThan(15);
});

it('a wolf behind a house whose quarry changes sides leaves the old way at once and is soon at the new place', async () => {
	const wolves = await rig('wolf');
	let tried = 0;
	for (const { block: { x, z } } of HAMLET) {
		const [from, first, then] = [{ x, z: z - 9 }, { x: x + 6, z: z + 9 }, { x: x - 6, z: z + 9 }];
		if ([from, first, then].some((p) => clearance(p) < 1) || [first, then].some((p) => clear(from, p)) || !path(from, first) || !path(from, then)) continue;
		tried++;
		const all = new Turns();
		const round = new Round(seekPath, REROUTES, all);
		const wolf = new Wolf(wolves.body(), wolves.clips, from, 0, { ground: () => 0, clear, clearance, round });
		wolf.at.set(from.x, 0, from.z);
		let [t, longest, still] = [0, 0, 0];
		const run = (to: { x: number; z: number }) => {
			const was = wolf.at.clone();
			all.frame();
			const bite = wolf.update(1 / 60, [{ at: new Vector3(to.x, 0, to.z), who: 0 }]);
			t += 1 / 60;
			still = wolf.does === 'hunt' && wolf.at.distanceTo(was) < 1e-3 ? still + 1 : 0;
			longest = Math.max(longest, still);
			return bite;
		};
		while (wolf.does !== 'hunt' && t < 10) run({ x, z: z - 15 });
		for (t = 0; (wolf.does !== 'hunt' || !round.way?.length) && t < 10; ) run(first);
		expect(round.way?.length).toBeGreaterThan(0);
		do run(then);
		while (wolf.does !== 'hunt');
		expect(round.way).toBeNull();
		for (t = 0; t < 12 && !run(then); );
		expect(t, `about the house at ${x}, ${z}`).toBeLessThan(8);
		expect(longest, 'frames it stood').toBeLessThan(4);
	}
	expect(tried).toBeGreaterThan(2);
});

it('a pack set on someone behind a house knows the way round before it runs', async () => {
	const wolves = await rig('wolf');
	let tried = 0;
	for (const { block: { x, z } } of HAMLET) {
		const across = [[0, 9], [3, 9], [6, 9], [9, 0], [9, 3], [9, 6]].flatMap(([a, b]) => [-1, 1].map((k) => [{ x: x - a * k, z: z - b * k }, { x: x + a * k, z: z + b * k }]));
		const [from, to] = across.find(([from, to]) => clearance(from) > 2 && clearance(to) > 1 && !clear(from, to) && path(from, to)) ?? [];
		if (!from || !to) continue;
		tried++;
		const all = new Turns();
		const pack = [-1, 0, 1].map((k) => {
			const round = new Round(seekPath, REROUTES, all);
			const wolf = new Wolf(wolves.body(), wolves.clips, from, 0, { ground: () => 0, clear, clearance, round });
			wolf.at.set(from.x + k, 0, from.z);
			return { wolf, round, blind: 0, began: 0 };
		});
		// The first has seen them and howls, the others have only heard it.
		(pack[0].wolf as unknown as { begin(does: string): void }).begin('howl');
		for (const { wolf } of pack.slice(1)) wolf.rouse(0);
		for (let t = 0; t < 5; t += TICK) {
			all.frame();
			for (const p of pack) {
				const was = p.wolf.at.clone();
				p.wolf.update(TICK, [{ at: new Vector3(to.x, 0, to.z), who: 0 }]);
				if (!p.round.way && !clear(p.wolf.at, to) && t < 1) p.blind += p.wolf.at.distanceTo(was);
				if (!p.began && p.wolf.at.distanceTo(was) > 1e-3) p.began = t;
			}
		}
		for (const { blind, began } of pack) {
			expect(blind, `metres run at the house at ${x}, ${z}`).toBeLessThan(0.05);
			expect(began).toBeGreaterThan(0);
		}
		expect(Math.max(...pack.slice(1).map((p) => p.began)), 'when the last of those that heard it ran').toBeLessThan(0.7);
	}
	expect(tried).toBeGreaterThan(2);
});

it.each([
	['their place is shut in', 2, 1.7, [0, -1], 3],
	['their place is shut in', 7, 1.7, [-1, -1], 3],
	['its own place is shut in', 5, 1.7, [-1, -1], 4],
	['its own place is shut in', 7, 1.7, [1, 0], 7],
] as const)('a wolf reaches and bites someone who stands by a house though %s (house %i)', async (_, n, off, [u, v], k) => {
	const wolves = await rig('wolf');
	const { block: b } = HAMLET[n];
	const [p, q] = [u * (b.w / 2 + off), v * (b.d / 2 + off)];
	const at = { x: b.x + p * Math.cos(b.yaw) + q * Math.sin(b.yaw), z: b.z - p * Math.sin(b.yaw) + q * Math.cos(b.yaw) };
	const start = Array.from({ length: 12 }, (_, i) => 11 + i / 2).map((far) => ({ x: at.x + Math.sin((k * Math.PI) / 4) * far, z: at.z + Math.cos((k * Math.PI) / 4) * far })).find((s) => clearance(s) > 0.8)!;
	const all = new Turns();
	const wolf = new Wolf(wolves.body(), wolves.clips, { ...start }, 0, { ground: () => 0, clear, clearance, round: new Round(seekReach, REROUTES, all) });
	wolf.at.set(start.x, 0, start.z);
	wolf.rouse(null);
	let bites = 0;
	for (let t = 0; t < 25 && !bites; t += 1 / 30) {
		all.frame();
		bites += +!!wolf.update(1 / 30, [{ at: new Vector3(at.x, 0, at.z), who: null }]);
	}
	expect(bites).toBe(1);
});
