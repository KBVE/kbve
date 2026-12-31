import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Arm, GRIPPING } from '../arms';
import { stations, type Bench } from '../benches';
import type { Trade } from '../craft';
import type { Game } from '../game';
import { inks } from '../gear';
import { Hands } from '../moves';
import { Pack } from '../pack';
import { surface } from '../psx';
import { rig } from '../rig.fixture';
import { itemdb } from '../rows';
import { Skills, needs } from '../skill';
import { HANDLE, SLANT } from '../sword';
import { tally } from '../tally';
import { EYE } from '../walker';
import { kitchen } from './kitchen';
import { physick } from './physick';

const DT = 1 / 60;
const { body } = await rig('character');
/** What other professions bring, where the rows have none of it. */
const BROUGHT = ['daisy', 'herb'].filter((ref) => !(ref in itemdb));

beforeEach(() => {
	vi.spyOn(Math, 'random').mockReturnValue(0.5);
	for (const ref of BROUGHT) Object.assign(itemdb, { [ref]: { name: ref, max_stack: 20 } });
});
afterEach(() => {
	vi.restoreAllMocks();
	for (const ref of BROUGHT) delete (itemdb as Record<string, unknown>)[ref];
});

function at(kind: Bench, level: number, far = 1.5) {
	const own = body();
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	hands.right.hold(new Object3D(), HANDLE, SLANT);
	const camera = new PerspectiveCamera();
	const pack = new Pack();
	const trades: Trade[] = [];
	const station = stations().find((s) => s.kind === kind)!;
	const from = new Vector3(Math.sin(station.yaw), 0, Math.cos(station.yaw));
	const feet = station.at.clone().addScaledVector(from, far);
	const game = {
		trades, pack, hands, own, later: [], fires: [], jolt: new Vector3(), skills: new Skills({ cooking: needs('cooking', level), alchemy: needs('alchemy', level) }), shield: { sheathed: true }, stage: { camera }, chambers: { wrought: surface({ map: inks() }) }, feet, me: { yaw: 0, pitch: 0 },
		leans: 0, sink: 0, thing: null, awake: true, menu: null, life: { dead: null }, rides: false, carries: null, swapping: false, blocking: false,
	} as unknown as Game;
	const run = kind === 'physick' ? physick(game, new Scene()) : kitchen(game, new Scene());
	const [mine] = trades;
	const eyes = station.at.y + (kind === 'hearth' ? EYE : 0.85);
	let now = 0;
	const step = (seconds = DT) => {
		for (let t = 0; t < seconds - 1e-6; t += DT) {
			camera.position.set(feet.x, eyes - game.sink, feet.z).addScaledVector(from, -game.leans);
			camera.lookAt(station.at);
			camera.updateMatrixWorld(true);
			run(DT, (now += DT));
			hands.update(DT, 0, false);
		}
	};
	const choose = (what: string) => {
		mine.asks = true;
		step();
		expect(mine.talk).not.toBeNull();
		mine.answers = Number(mine.talk!.choices.find(([, says]) => says.startsWith(what))![0]);
		step(1);
	};
	return { game, mine, pack, step, choose, hands };
}

describe('a hearth', () => {
	it('roasts meat that is turned in time, and takes the meat', () => {
		const { game, mine, pack, step, choose, hands } = at('hearth', 0);
		pack.add('meat', 1);
		tally.opens(game);
		step();
		expect(mine.at).toBe(true);
		choose('Roast Meat');
		expect([mine.talk, mine.out, mine.gauge !== null]).toEqual([null, true, true]);
		mine.holds = true;
		for (let t = 0; t < 40 && mine.gauge; t += DT) {
			if (mine.gauge.heat > 0.6) mine.turns = true;
			step();
		}
		step(2);
		expect([pack.count('meat'), pack.count('roast-meat'), mine.out, hands.works]).toEqual([0, 1, false, null]);
		expect(game.skills.xp.cooking).toBeGreaterThan(0);
		expect(tally.owes().map(({ kind, by, changes }) => [kind, by, changes])).toEqual([['made', 'roast-meat', [['meat', -1]]], ['made', 'roast-meat', [['roast-meat', 1]]]]);
	});

	it('takes the meat of whoever burns it, and nothing of whoever leaves', () => {
		const { mine, pack, step, choose } = at('hearth', 0);
		pack.add('meat', 1);
		step();
		choose('Roast Meat');
		mine.asks = true;
		step(1.5);
		expect([mine.out, pack.count('meat')]).toEqual([false, 1]);
		choose('Roast Meat');
		mine.holds = true;
		step(12);
		expect([mine.out, pack.count('meat'), pack.count('roast-meat')]).toEqual([false, 0, 0]);
	});

	it('is not begun without what it takes, or without the skill', () => {
		const { mine, step, choose } = at('hearth', 0);
		step();
		choose('Roast Meat');
		expect([mine.out, mine.talk !== null]).toEqual([false, true]);
	});

	it('packs a hundred of one thing into a meal, for whoever has some', () => {
		const { mine, pack, step, choose } = at('hearth', 0);
		pack.add('egg', 100);
		step();
		mine.asks = true;
		step();
		const meals = () => mine.talk!.choices.find(([, says]) => says.startsWith('Meal'));
		if (!meals()) {
			mine.answers = 9;
			step();
		}
		const meal = meals();
		expect(meal).toBeDefined();
		mine.answers = Number(meal![0]);
		step(1);
		for (let k = 0; k < 3; k++) {
			mine.strikes = true;
			step(0.2);
		}
		step(2);
		expect([pack.count('egg'), pack.count('meal'), choose.length]).toEqual([0, 1, 1]);
	});
});

describe('the quern', () => {
	it('is there to be milled at', () => {
		const { mine, step } = at('quern', 0, 0.9);
		step();
		expect(mine.at).toBe(true);
	});
});

describe('the physick table', () => {
	it('gives a potion to whoever grinds, and adds at the shade in the book', () => {
		const { mine, pack, step, choose, hands } = at('physick', 0, 0.9);
		pack.add('daisy' as never, 2);
		pack.add('herb' as never, 1);
		step();
		expect(mine.at).toBe(true);
		choose('Potion');
		expect([mine.out, mine.gauge !== null]).toEqual([true, true]);
		for (let t = 0; t < 5 && mine.gauge; t += DT) {
			mine.holds = mine.gauge.heat < 0.74;
			step();
		}
		expect(mine.gauge).toBeNull();
		// Haste spoils it, and what went in is gone.
		for (let k = 0; k < 3; k++) {
			mine.strikes = true;
			step();
		}
		step(2);
		expect([mine.out, hands.works, pack.count('daisy' as never)]).toEqual([false, null, 0]);
	});
});
