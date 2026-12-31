import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { describe, expect, it, vi } from 'vitest';
import { Arm, GRIPPING } from '../arms';
import type { Trade } from '../craft';
import type { Game } from '../game';
import { Hands } from '../moves';
import { Pack, nameFor } from '../pack';
import { rig } from '../rig.fixture';
import { Skills, needs } from '../skill';
import { HANDLE, SLANT } from '../sword';
import { HAMLET, ground, road, woods } from '../valley';
import { EYE } from '../walker';
import { FRAME, PIECES, SHOP, bent } from '../woodshop';
import { carpentry } from './carpentry';

const DT = 1 / 60;
const { body } = await rig('character');

function at(level: number) {
	const own = body();
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	hands.right.hold(new Object3D(), HANDLE, SLANT);
	const camera = new PerspectiveCamera();
	const pack = new Pack();
	const trades: Trade[] = [];
	const y = ground(SHOP);
	const feet = new Vector3(SHOP.x, y, SHOP.z + 0.95);
	const game = {
		trades, pack, hands, own, later: [], jolt: new Vector3(), skills: new Skills({ carpentry: needs('carpentry', level) }), shield: { sheathed: true }, stage: { camera, spread: 1 }, feet, me: { yaw: 0, pitch: 0 }, legs: {},
		leans: 0, sink: 0, awake: true, menu: null, life: { dead: null }, rides: false, carries: null, swapping: false, blocking: false,
	} as unknown as Game;
	const run = carpentry(game, new Scene());
	const [mine] = trades;
	/** Where on the bench the player looks, in metres from its middle. */
	const looks = { x: 0, y: 0 };
	let now = 0;
	const step = (seconds = DT) => {
		for (let t = 0; t < seconds - 1e-6; t += DT) {
			camera.position.set(feet.x, y + EYE - game.sink, feet.z - game.leans);
			camera.lookAt(SHOP.x + looks.x, y + SHOP.high, SHOP.z + SHOP.near - looks.y);
			camera.updateMatrixWorld(true);
			run(DT, (now += DT));
			hands.update(DT, 0, false);
		}
	};
	const choose = (what: string) => {
		mine.asks = true;
		step();
		for (let page = 0; page < 3; page++) {
			const found = mine.talk!.choices.find(([, says]) => says.startsWith(what));
			mine.answers = Number(found?.[0] ?? 9);
			step();
			if (found) break;
		}
		step(0.8);
	};
	return { mine, pack, game, looks, step, choose, hands };
}

describe("the carpenter's bench", () => {
	it('stands on level ground by the woodcutter, clear of walls, the road and trees', () => {
		const y = ground(SHOP);
		for (const [x, z] of [[-0.7, -0.3], [0.7, -0.3], [-0.7, 1.2], [0.7, 1.2]]) expect(ground({ x: SHOP.x + x, z: SHOP.z + z })).toBeCloseTo(y, 1);
		for (const w of HAMLET[11].walls) expect(Math.abs(SHOP.x - w.x) > w.w / 2 + 0.75 || Math.abs(SHOP.z - w.z) > w.d / 2 + 0.31).toBe(true);
		expect(Math.abs(SHOP.x - road(SHOP.z))).toBeGreaterThan(3);
		expect(woods().every((t) => Math.hypot(t.x - SHOP.x, t.z - SHOP.z) > 2.5)).toBe(true);
	});

	it('saws a log into planks for whoever keeps the saw to its line', () => {
		const { mine, pack, looks, step, choose, hands, game } = at(0);
		pack.add('log', 1);
		step();
		expect([mine.at, mine.out]).toEqual([true, false]);
		choose('Plank');
		expect([mine.out, mine.gauge?.flaws]).toEqual([true, 0]);
		for (let t = 0; t < 20 && mine.gauge; t += DT) {
			mine.holds = true;
			// Where the saw is along the board, and leant against how far it is off.
			looks.x = (mine.gauge.done - 0.5) * 0.84;
			looks.y = (0.5 - mine.gauge.heat) * 0.2;
			step();
		}
		step(2);
		expect([pack.count('log'), pack.count('plank'), mine.out, hands.works]).toEqual([0, 2, false, null]);
		expect(game.skills.xp.carpentry).toBe(16);
	});

	it('leaves unfinished work as it was, and takes nothing for it', () => {
		const { mine, pack, step, choose } = at(0);
		pack.add('log', 1);
		step();
		choose('Plank');
		mine.holds = true;
		step(0.5);
		const { done } = mine.gauge!;
		expect(done).toBeGreaterThan(0);
		mine.holds = false;
		mine.asks = true;
		step(1.5);
		expect([mine.out, pack.count('log')]).toEqual([false, 1]);
		choose('Plank');
		expect(mine.gauge!.done).toBe(done);
	});

	it('turns a page to what takes more skill, and thins a bow where it is stiff', () => {
		const { mine, pack, looks, step, choose } = at(10);
		pack.add('ash-log', 1);
		pack.add('spider-silk', 2);
		step();
		choose('Recurve Bow');
		expect(mine.out).toBe(true);
		// It is spoiled by whoever only ever scrapes one place.
		const [[ax, ay], [bx, by]] = bent(Array(PIECES).fill(0.8))[2];
		[looks.x, looks.y] = [(ax + bx) / 2, (ay + by) / 2];
		for (let k = 0; k < 14 && mine.gauge; k++) {
			step(0.1);
			mine.strikes = true;
			step(0.3);
		}
		step(2);
		expect([mine.out, pack.count('ash-log'), pack.count('recurve-bow')]).toEqual([false, 0, 0]);
	});

	it('bolts planks and rope into a palisade section with either metal, which teaches engineering', () => {
		// The first bolt is the one that is begun.
		vi.spyOn(Math, 'random').mockReturnValue(0);
		for (const bolts of ['iron-bolts', 'bronze-bolts'] as const) {
			const { mine, pack, looks, step, choose, game } = at(0);
			pack.add('plank', 4);
			pack.add('rope', 1);
			pack.add(bolts, 4);
			step();
			mine.asks = true;
			step();
			for (let page = 0; page < 3 && mine.talk; page++) {
				const found = mine.talk.choices.find(([, says]) => says.startsWith('Palisade Section') && says.includes(nameFor(bolts)));
				mine.answers = Number(found?.[0] ?? 9);
				step();
				if (found) break;
			}
			step(0.8);
			expect(mine.out).toBe(true);
			for (let k = 0; k < 40 && mine.gauge; k++) {
				const a = ([2, 1, 3, 0][k % 4] + 0.5) * (Math.PI / 2);
				[looks.x, looks.y] = [Math.cos(a) * FRAME.wide, Math.sin(a) * FRAME.deep];
				step(0.1);
				mine.strikes = true;
				step(0.3);
			}
			step(2);
			expect([mine.out, pack.count('plank'), pack.count('rope'), pack.count(bolts), pack.count('palisade-section')], bolts).toEqual([false, 0, 0, 0, 1]);
			expect(game.skills.xp.engineering).toBeGreaterThan(0);
			expect(game.skills.level('carpentry')).toBe(0);
		}
		vi.restoreAllMocks();
	});

	it('asks for the skill and for what it takes', () => {
		const { mine, step, choose } = at(0);
		step();
		choose('Stool');
		expect([mine.out, mine.talk !== null]).toEqual([false, true]);
	});
});
