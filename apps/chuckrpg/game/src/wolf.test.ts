import { AnimationClip, Object3D, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { DEN, DENS } from './den';
import { home } from './horse';
import { npcdb } from './rows';
import { ALTAR, TARN, flooded, height, planted, road, woods } from './valley';
import { belongings } from './belongings';
import { Round, Turns } from './search';
import { REROUTES, SEAMS, Wolf, type Bite, type Land, type Prey } from './wolf';

const { behavior } = npcdb['timber-wolf'];
/** Its joints as it stands, each with what it hangs from: enough of the rig for its limbs. */
const JOINTS: [string, string, number, number, number][] = [
	['Pelvis', '', 0, 0.62, -0.35], ['Spine1', 'Pelvis', 0, 0.66, 0.05], ['Neck', 'Spine1', 0, 0.68, 0.38], ['Neck2', 'Neck', 0, 0.76, 0.56], ['Head', 'Neck2', 0, 0.8, 0.68],
	['Tail', 'Pelvis', 0, 0.62, -0.5], ['Tail5', 'Tail', 0, 0.3, -1],
	...['L', 'R'].flatMap((s, i): [string, string, number, number, number][] => {
		const k = i ? -1 : 1;
		return [[`${s}-UpperArm`, 'Spine1', 0.1 * k, 0.55, 0.35], [`${s}-Hand`, `${s}-UpperArm`, 0.1 * k, 0.05, 0.38], [`${s}-Thigh`, 'Pelvis', 0.1 * k, 0.55, -0.4], [`${s}-Foot`, `${s}-Thigh`, 0.1 * k, 0.05, -0.45]];
	}),
];
const CLIPS = Object.entries({ Walk: 1, Run: 0.53, IdleBreathe: 2, IdleLookAround: 10, IdleAggressive: 2, Bite: 0.67, JumpBite: 0.83, GetHitFront: 0.67, GetHitLeft: 0.67, GetHitRight: 0.67, Death: 2.07, Howl: 2.83, GoToRest: 1, Rest: 2, RestToGoBackUp: 1.5 }).map(([name, long]) => new AnimationClip(name, long, []));
const OPEN: Land = { ground: () => 0, clear: () => true };
const den = { x: 0, z: 0 };

function wolf(land = OPEN, seed = 1): Wolf {
	const root = new Object3D();
	const all = new Map<string, { o: Object3D; at: Vector3 }>([['', { o: root, at: new Vector3() }]]);
	for (const [name, under, ...p] of JOINTS) {
		const [o, at, parent] = [new Object3D(), new Vector3(...p), all.get(under)!];
		o.name = `Wolf_-${name}`;
		o.position.copy(at).sub(parent.at);
		parent.o.add(o);
		all.set(name, { o, at });
	}
	let s = seed;
	const random = () => (s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	return new Wolf(root, CLIPS, den, 0, land, random);
}

const alone = (at: Vector3 | null): Prey[] => (at ? [{ at, who: null }] : []);

/** Runs it with the player where `player` says, or all it could go for, and gives back every bite and when it came, in seconds. */
function run(w: Wolf, seconds: number, player: (t: number) => Vector3 | Prey[] | null, each: () => boolean | void = () => {}): { bite: Bite; t: number }[] {
	const bites: { bite: Bite; t: number }[] = [];
	for (let i = 0; i < seconds * 60; i++) {
		const there = player(i / 60);
		const bite = w.update(1 / 60, Array.isArray(there) ? there : alone(there));
		if (bite) bites.push({ bite, t: i / 60 });
		if (each()) break;
	}
	return bites;
}

describe('the wolves', () => {
	it('keep a clearing in a thick grove, far from the altar, the herd and the road', () => {
		const grove = woods().filter((t) => Math.hypot(t.x - DEN.x, t.z - DEN.z) < 16);
		expect(grove.length).toBeGreaterThan(8);
		expect(Math.min(...grove.map((t) => Math.hypot(t.x - DEN.x, t.z - DEN.z) - 1.5 * t.size))).toBeGreaterThan(2.9);
		expect(Math.hypot(DEN.x - ALTAR.x, DEN.z - ALTAR.z)).toBeGreaterThan(50);
		expect(Math.hypot(DEN.x - home.x, DEN.z - home.z)).toBeGreaterThan(40);
		expect(Math.abs(DEN.x - road(DEN.z))).toBeGreaterThan(20);
	});

	it('have a second den in a grove by the tarn, on level ground off the road', () => {
		const [first, { x, z }] = DENS;
		expect(first).toMatchObject(DEN);
		const grove = planted({ x: TARN.x, z: TARN.z }).filter((t) => Math.hypot(t.x - x, t.z - z) < 16);
		expect(grove.length).toBeGreaterThan(8);
		expect(Math.min(...grove.map((t) => Math.hypot(t.x - x, t.z - z) - 1.5 * t.size))).toBeGreaterThan(2.9);
		expect(Math.hypot(x - TARN.x, z - TARN.z)).toBeLessThan(110);
		expect(Math.abs(x - road(z))).toBeGreaterThan(20);
		expect(Math.hypot(height(x + 1, z) - height(x - 1, z), height(x, z + 1) - height(x, z - 1)) / 2).toBeLessThan(0.3);
		expect(flooded(x, z)).toBe(0);
	});

	it('stroll about their den and stay near it with nobody about', () => {
		const w = wolf();
		let most = 0;
		let moved = 0;
		const was = w.at.clone();
		run(w, 120, () => null, () => {
			most = Math.max(most, Math.hypot(w.at.x - den.x, w.at.z - den.z));
			moved += w.at.distanceTo(was);
			was.copy(w.at);
		});
		expect(moved).toBeGreaterThan(3);
		expect(most).toBeLessThan(behavior.wander_radius + 1);
		expect(w.hunting).toBe(false);
	});

	it('leave alone a player who keeps their distance', () => {
		const w = wolf();
		run(w, 30, () => new Vector3(behavior.aggro_range + 3, 0, 0));
		expect(w.hunting).toBe(false);
	});

	it('run at one who comes near, bite them, and wait between bites', () => {
		const w = wolf();
		const player = new Vector3(0, 0, 8);
		const bites = run(w, 20, () => player);
		expect(bites.length).toBeGreaterThan(2);
		expect(bites[0].t).toBeLessThan(6);
		for (const [a, b] of bites.slice(1).map((b, i) => [bites[i], b])) expect(b.t - a.t).toBeGreaterThan(1);
		for (const { bite } of bites) expect(bite.harm).toBeGreaterThan(0);
		expect(Math.hypot(w.at.x - player.x, w.at.z - player.z)).toBeLessThan(5);
	});

	it.each([[0, true], [1.2, true], [3.4, false], [-3.4, false]])('with the player %d m over them bite: %s', (up, bitten) => {
		const w = wolf();
		const at = new Vector3(3, w.at.y + up, 1);
		expect(run(w, 20, () => at).length > 0).toBe(bitten);
	});

	it.each([1, 2, 3, 4])('bite who stands %d m beside one a floor over them', (beside) => {
		const w = wolf();
		const all = (up: number) => [{ at: new Vector3(3, up, 1), who: null }, { at: new Vector3(3, 0, 1 + beside), who: 7 }];
		run(w, 3, () => all(0));
		const bites = run(w, 20, () => all(3.4));
		expect([bites.length > 0, bites.every(({ bite }) => bite.who === 7)]).toEqual([true, true]);
	});

	it('do not stay under who is a floor over them', () => {
		const w = wolf();
		const hunts = (up: number, seconds: number) => (run(w, seconds, () => new Vector3(3, up, 1)), w.hunting);
		expect([hunts(3.4, 10), hunts(0, 4), hunts(3.4, 2), hunts(3.4, 10), hunts(3.4, 20), hunts(0, 20)]).toEqual([false, true, true, false, false, true]);
	});

	it('would sooner have one who guards the player, unless that one is far off', () => {
		const after = (z: number) => run(wolf(), 6, () => [{ at: new Vector3(3, 0, 1), who: null }, { at: new Vector3(-3, 0, z), who: 7, guards: true }])[0].bite.who;
		expect(after(4)).toBe(7);
		expect(after(20)).toBe(null);
	});

	it('do not bite one who is behind them', () => {
		const w = wolf();
		w.figure.rotation.y = 0;
		run(w, 2, () => new Vector3(0, 0, 6), () => w.does === 'hunt');
		w.figure.rotation.y = Math.PI;
		const player = new Vector3(0, 0, w.at.z + 1);
		expect(w.update(1 / 60, alone(player))).toBeNull();
	});

	it('are shaken by a blow, and fall for good once enough of them is cut', () => {
		const w = wolf();
		run(w, 6, () => new Vector3(0, 0, 4), () => w.does === 'hunt');
		w.hit(new Vector3(0, 0, -1));
		expect(w.does).toBe('shaken');
		const chest = w.limbs.find((l) => l.name === 'chest')!;
		for (let i = 0; i < 40 && !w.fallen; i++) w.cut(chest, 1);
		expect(w.fallen).toBe(true);
		expect(w.left).toBe(0);
		expect(run(w, 10, () => new Vector3(0, 0, w.at.z + 1))).toHaveLength(0);
	});

	it('give up the hunt past their leash, go home and are whole again', () => {
		const w = wolf();
		const chest = w.limbs.find((l) => l.name === 'chest')!;
		run(w, 4, () => new Vector3(0, 0, 6), () => w.does === 'hunt');
		w.cut(chest, 1);
		expect(w.left).toBeLessThan(1);
		run(w, 60, (t) => new Vector3(0, 0, 6 + t * 4), () => w.does === 'home');
		expect(w.does).toBe('home');
		run(w, 120, () => null, () => w.does === 'idle');
		expect(w.does).toBe('idle');
		expect(Math.hypot(w.at.x - den.x, w.at.z - den.z)).toBeLessThan(3);
		expect(w.left).toBe(1);
	});

	it('do not walk through what stands in their way', () => {
		const w = wolf({ ground: () => 0, clear: () => false });
		run(w, 20, () => new Vector3(0, 0, 8));
		expect(Math.hypot(w.at.x, w.at.z)).toBeLessThan(1e-6);
	});

	it('stand on the ground and lean with it', () => {
		const w = wolf({ ground: (_, z) => z * 0.5, clear: () => true });
		w.figure.rotation.y = 0;
		w.update(1 / 60, []);
		expect(w.at.y).toBeCloseTo(0, 1);
		expect(w.figure.rotation.x).toBeLessThan(-0.3);
	});

	it('go for an ally who is nearer than the player, and keep to them', () => {
		const w = wolf();
		const ally = new Vector3(0, 0, 5);
		const player = new Vector3(10.5, 0, 0);
		const bites = run(w, 15, () => [{ at: player, who: null }, { at: ally, who: 7 }]);
		expect(bites.length).toBeGreaterThan(1);
		expect(bites.every(({ bite }) => bite.who === 7)).toBe(true);
		player.set(w.at.x + (w.at.x - ally.x) * 0.5, 0, w.at.z + (w.at.z - ally.z) * 0.5);
		expect(run(w, 6, () => [{ at: player, who: null }, { at: ally, who: 7 }]).some(({ bite }) => bite.who === null)).toBe(false);
	});

	it('lose their tail to a blow while they stand, and their head and legs only once they are down', () => {
		const w = wolf();
		const limb = (name: string) => w.limbs.find((l) => l.name === name)!;
		expect(w.cut(limb('head'), 3)).not.toBe('off');
		expect(w.cut(limb('fore_l'), 3)).not.toBe('off');
		expect(w.cut(limb('tail'), 2)).toBe('off');
		w.lose(SEAMS.at('tail', 0.5));
		expect(w.gone).not.toBe(0);
		expect(w.limbs.find((l) => l.name === 'tail')?.left ?? 0).toBeLessThan(1);
		for (let i = 0; i < 40 && !w.fallen; i++) w.cut(limb('chest'), 1);
		expect(w.fallen).toBe(true);
		const head = limb('head');
		head.health = 1;
		expect(w.cut(head, 1)).toBe('off');
		w.lose(SEAMS.of('head')[0]);
		expect(w.limbs.some((l) => l.name === 'head')).toBe(false);
	});

	it('give a pelt and a few fangs to whoever skins them', () => {
		const pack = belongings('timber-wolf', '1');
		expect(pack.count('wolf-pelt')).toBe(1);
		expect(pack.count('wolf-fang')).toBeGreaterThan(0);
		expect(pack.count('coin')).toBe(0);
	});

	it('go round a tree between them and whom they hunt', () => {
		const tree = { x: 0, z: 4 };
		const apart = (a: { x: number; z: number }, b: { x: number; z: number }) => {
			const [dx, dz] = [b.x - a.x, b.z - a.z];
			const k = Math.max(0, Math.min(1, ((tree.x - a.x) * dx + (tree.z - a.z) * dz) / (dx * dx + dz * dz || 1)));
			return Math.hypot(a.x + dx * k - tree.x, a.z + dz * k - tree.z);
		};
		const all = new Turns();
		const land: Land = { ground: () => 0, clear: (a, b) => apart(a, b) > 1, round: new Round(function* (_, to) { return [{ x: 2.2, z: 2.5 }, { x: 2.2, z: 5.5 }, to]; }, REROUTES, all) };
		const w = wolf(land);
		const player = new Vector3(0, 0, 8.5);
		const bites = run(w, 20, () => (all.frame(), player));
		expect(bites.length).toBeGreaterThan(0);
		expect(w.at.z).toBeGreaterThan(tree.z);
	});

	it('look for the way while they howl, and do not stand long for one that is not found', () => {
		const barred = (search: () => Generator<void, { x: number; z: number }[] | null>) => {
			const all = new Turns();
			const round = new Round(search, REROUTES, all);
			const w = wolf({ ground: () => 0, clear: (a, b) => Math.hypot(a.x - b.x, a.z - b.z) < 2, round });
			let ran: number | null = null;
			const known: boolean[] = [];
			return { w, known, ran: () => ran, go: (seconds: number, at: Vector3) => run(w, seconds, (t) => (all.frame(), w.does === 'hunt' && known.push(!!round.way), w.at.length() > 0.01 && (ran ??= t), at)) };
		};
		const howls = barred(function* () {
			for (let k = 0; k < 90; k++) yield;
			return [{ x: 5, z: 5 }];
		});
		howls.go(4, new Vector3(0, 0, 9));
		expect(howls.known.length).toBeGreaterThan(0);
		expect(howls.known.every(Boolean)).toBe(true);
		const never = barred(function* () {
			for (;;) yield;
		});
		never.w.rouse();
		never.go(2, new Vector3(0, 0, 9));
		expect(never.ran()).toBeGreaterThan(0.5);
		expect(never.ran()).toBeLessThan(0.8);
	});

	it('do not leap at what bars them while they stand for their first way', () => {
		for (let seed = 1; seed <= 20; seed++) {
			const all = new Turns();
			const round = new Round(function* () {
				for (;;) yield;
			}, REROUTES, all);
			const w = wolf({ ground: () => 0, clear: () => false, round }, seed);
			w.rouse();
			run(w, 0.55, () => (all.frame(), expect(w.does, `with seed ${seed}`).toBe('hunt'), new Vector3(0, 0, 3)));
		}
	});

	it('bite whom they reach though the way there leads aside of them', () => {
		const all = new Turns();
		const round = new Round(function* () {
			return [{ x: 5, z: 0 }, { x: 5, z: 5 }];
		}, REROUTES, all);
		const w = wolf({ ground: () => 0, clear: (a, b) => Math.hypot(a.x - b.x, a.z - b.z) < 1, round });
		w.rouse();
		expect(run(w, 4, () => (all.frame(), new Vector3(0, 0, -1.4))).length).toBeGreaterThan(0);
	});

	it('go round a thin wall to bite, and not through it', () => {
		const wall = (a: { x: number; z: number }, b: { x: number; z: number }) => (a.z - 0.7) * (b.z - 0.7) < 0 && Math.min(a.x, b.x) < 3;
		for (let seed = 1; seed <= 20; seed++) {
			const all = new Turns();
			const round = new Round(function* (from, to) {
				return from.z < 0.7 ? [{ x: 4, z: 0 }, { x: 4, z: 1.4 }, to] : [to];
			}, REROUTES, all);
			const w = wolf({ ground: () => 0, clear: (a, b) => !wall(a, b), walls: wall, round }, seed);
			w.rouse();
			const from: number[] = [];
			run(w, 8, () => (all.frame(), new Vector3(0, 0, 1.4)), () => w.does === 'bite' && void from.push(w.at.z));
			const bites = run(w, 4, () => (all.frame(), new Vector3(0, 0, 1.4)), () => w.does === 'bite' && void from.push(w.at.z));
			expect(Math.min(...from), `with seed ${seed}`).toBeGreaterThan(0.7);
			expect(bites.length, `with seed ${seed}`).toBeGreaterThan(0);
		}
	});

	it('do not bite whom a wall comes before as their jaws close', () => {
		let w: Wolf;
		const jaws = (shuts: boolean) => {
			w = wolf({ ground: () => 0, clear: () => true, walls: () => shuts && ['bite', 'leap'].includes(w.does) });
			w.rouse();
			return run(w, 6, () => new Vector3(0, 0, 1.4)).length;
		};
		expect(jaws(false)).toBeGreaterThan(0);
		expect(jaws(true)).toBe(0);
	});

	it('look for a wall from the height a leap up a slope has brought them to', () => {
		const slope = (z: number) => 0.6 * z;
		const bites = (above: number) => {
			const walls: Land['walls'] = (a, b) => {
				const low = slope(a.z + 0.3) + above;
				return w.does === 'leap' && a.y + ((b.y - a.y) * 0.3) / (b.z - a.z) > low;
			};
			const w: Wolf = wolf({ ground: (_, z) => slope(z), clear: () => true, walls });
			const them = new Vector3();
			let leapt = false;
			w.rouse();
			return run(w, 6, () => (leapt ? them : them.set(0, slope(w.at.z + 3.2), w.at.z + 3.2)), () => (leapt ||= w.does === 'leap') && w.does !== 'leap').length;
		};
		expect([bites(-0.02), bites(0.02)]).toEqual([0, 1]);
	});

	it('go as the zone has them, and leave it to say what a blow does', () => {
		const w = wolf();
		const told: [number, boolean][] = [];
		w.told = (harm, shakes) => told.push([harm, shakes]);
		const led = { kind: 'timber-wolf' as const, x: 3, y: 0, z: 4, yaw: 1, left: 0.5, does: 'hunt' as const, begun: 4, pace: 4 };
		w.follow(1 / 60, led);
		expect([w.at.x, w.at.z, w.yaw, w.left, w.does]).toEqual([3, 4, 1, 0.5, 'hunt']);
		w.hit(new Vector3(0, 0, 1));
		w.cut(w.limbs.find((l) => l.name === 'chest')!, 30);
		expect([told, w.fallen, w.does]).toEqual([[[0, true], [120, false]], null, 'hunt']);
		w.follow(1 / 60, { ...led, left: 0, does: 'die' as never, begun: 5 });
		expect([w.fallen, w.left]).toEqual([true, 0]);
		w.hit(new Vector3(0, 0, 1));
		expect(told).toHaveLength(2);
	});

	it('back out from against a trunk they were pushed into', () => {
		const tree = { x: 0.3, z: 0.2 };
		const room = (p: { x: number; z: number }) => Math.hypot(p.x - tree.x, p.z - tree.z) - 1;
		const w = wolf({ ground: () => 0, clear: (_, b) => room(b) > 0, clearance: room });
		run(w, 6, () => new Vector3(0, 0, 8));
		expect(room(w.at)).toBeGreaterThan(0);
		expect(w.at.z).toBeGreaterThan(2);
	});

	it.each<[string, Land['ground']]>([
		['a slope', (x, z) => 0.6 * x + 0.3 * z],
		['the foot of a bank', (x) => Math.max(0, x) * 0.8],
		['the brow of a bank', (x) => Math.min(0, x) * 0.8],
	])('lie on %s when dead, with no limb in the ground', (_, ground) => {
		for (let k = 0; k < 8; k++) {
			const w = wolf({ ground, clear: () => true });
			// On its side, as its death leaves it.
			const joint = (name: string) => w.figure.getObjectByName(`Wolf_-${name}`)!.position;
			joint('Pelvis').y = 0.16;
			joint('Tail5').y = 0;
			for (const leg of ['L-Hand', 'R-Hand', 'L-Foot', 'R-Foot']) joint(leg).set(0.5, -0.05, joint(leg).z);
			w.follow(1 / 60, { kind: 'timber-wolf', x: 0, y: 0, z: 0, yaw: k * 0.785, left: 0, does: 'die' as never, begun: 1, pace: 0 });
			for (let i = 0; i < 180; i++) w.update(1 / 60, []);
			const depths = w.limbs.flatMap((l) => [l.a, l.b].map((p) => ground(p.x, p.z) - p.y));
			expect(Math.max(...depths)).toBeLessThan(0.03);
			const trunk = w.limbs.filter((l) => /chest|belly/.test(l.name)).flatMap((l) => [l.a, l.b].map((p) => p.y - ground(p.x, p.z) - l.r));
			expect(Math.min(...trunk)).toBeLessThan(0.05);
		}
	});
});
