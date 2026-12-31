import { Box3, Group, Mesh, Object3D, PerspectiveCamera, Scene, Vector3, type BufferGeometry, type Color, type ShaderMaterial } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Arm, GRIPPING } from '../arms';
import { BED, embers } from '../forge';
import type { Game } from '../game';
import { HAMMER } from '../gear';
import { Hands } from '../moves';
import { Pack, nameFor, type Ref } from '../pack';
import { rig } from '../rig.fixture';
import { itemdb } from '../rows';
import { salvages } from '../salvage';
import { Skills, action, needs } from '../skill';
import { HANDLE, SLANT } from '../sword';
import { tally } from '../tally';
import { EYE } from '../walker';
import { gloss, words } from '../words';
import { BAR, smithy } from './smithy';
import { Thing } from './things';

const DT = 1 / 60;
const { body } = await rig('character');
/** The top of the smithy's own anvil and forge over its floor, and how near each can be stood at, in metres. */
const TOP = { anvil: 1.02, forge: 0.82 };

// Metal that is even to begin with, and nothing to spare.
beforeEach(() => void vi.spyOn(Math, 'random').mockReturnValue(0.5));
afterEach(() => {
	vi.restoreAllMocks();
	Thing.length = 0;
});

function at(kind: 'forge' | 'anvil', level: number, far = 0.95) {
	const own = body();
	own.rotation.y = Math.PI;
	own.position.set(0, -EYE, 0.02);
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	hands.right.hold(new Object3D(), HANDLE, SLANT);
	const camera = new PerspectiveCamera();
	const half = kind === 'anvil' ? 0.25 : 0.89;
	Thing[0] = { at: 0, key: '', house: '', parts: [{ mesh: new Mesh(), item: { name: `SM_${kind === 'forge' ? 'Forge' : 'Anvil'}_A` } }], box: new Box3(new Vector3(-half, 0.1, -half), new Vector3(half, TOP[kind], half)), in: null, holds: [] } as unknown as (typeof Thing)[number];
	const pack = new Pack();
	const smith = { asks: false, answers: null as number | null, strikes: false, heats: false, out: false, at: false, talk: null, says: [], work: null } as Game['smith'];
	const game = {
		smith, forge: { heat: 0, blown: 0 }, pack, hands, own, later: [], skills: new Skills({ smithing: needs('smithing', level) }), shield: { sheathed: true }, stage: { camera }, feet: { x: 0, y: 0, z: far }, me: { yaw: 0, pitch: 0 },
		leans: 0, sink: 0, thing: 0, awake: true, menu: null, life: { dead: null }, rides: false, carries: null, swapping: false, blocking: false,
	} as unknown as Game;
	const scene = new Scene();
	const run = smithy(game, scene);
	const look = new Vector3(0, TOP[kind], 0);
	const tool = hands.right.grip.children.at(-1)!;
	const step = (seconds = DT) => {
		for (let t = 0; t < seconds - 1e-6; t += DT) {
			camera.position.set(0, EYE - game.sink, far - game.leans);
			camera.lookAt(look);
			camera.updateMatrixWorld(true);
			run(DT, 0);
			hands.update(DT, 0, false);
			own.updateMatrixWorld(true);
		}
	};
	const head = () => camera.localToWorld(tool.localToWorld(new Vector3(0, HAMMER.head, 0)));
	/** Opens the list and picks what is called so, turning it over until that is there. */
	const choose = (what: string) => {
		smith.asks = true;
		step();
		expect(smith.talk).not.toBeNull();
		const on = () => smith.talk!.choices.find(([, says]) => says.startsWith(what));
		for (let k = 0; k < 3 && !on(); k++) {
			smith.answers = 9;
			step();
		}
		smith.answers = Number(on()![0]);
		step();
	};
	return { game, scene, smith, pack, step, look, head, choose, hands };
}

describe('the forge', () => {
	it('makes a bar of ore for whoever keeps the heat right, and takes the ore', () => {
		const { game, smith, pack, step, choose, hands } = at('forge', 0);
		pack.add('copper-ore', 2);
		tally.opens(game);
		step();
		expect(smith.at).toBe(true);
		choose('Copper Bar');
		expect([smith.talk, smith.out]).toEqual([null, true]);
		// Only what is on the anvil goes back in the fire.
		smith.heats = true;
		for (let t = 0; t < 30 && smith.work; t += DT) {
			if (smith.work.heat < 0.66) smith.strikes = true;
			step();
		}
		step(1);
		expect([pack.count('copper-ore'), pack.count('copper-bar'), smith.out, hands.works]).toEqual([1, 1, false, null]);
		expect(game.skills.xp.smithing).toBe(16);
		expect(tally.owes().map(({ kind, by, changes, learnt }) => [kind, by, changes, learnt])).toEqual([['made', 'smelt-copper-bar', [['copper-ore', -1]], []], ['made', 'smelt-copper-bar', [['copper-bar', 1]], [['smithing', 16]]]]);
	});

	it('takes nothing from whoever leaves it, or has not learnt enough, or has not all it takes', () => {
		const { smith, pack, step, choose } = at('forge', 0);
		pack.add('copper-ore', 1);
		step();
		choose('Iron Bar');
		expect([smith.out, smith.talk !== null]).toEqual([false, true]);
		smith.answers = 1;
		step(1);
		expect(smith.out).toBe(true);
		smith.asks = true;
		step(1);
		expect([smith.out, pack.count('copper-ore')]).toEqual([false, 1]);
		pack.take('copper-ore');
		choose('Copper Bar');
		expect(smith.out).toBe(false);
	});
});

describe('what is melted', () => {
	const old = 'vanguard-gauntlets';
	const COALS = embers().getAttribute('position');
	/** Has ore or old gear in the fire, and what is seen of it. */
	const melting = (gear: boolean, far?: number) => {
		const all = at('forge', 99, far);
		all.pack.add(gear ? old : 'copper-ore', 1);
		all.pack.add('coal', 1);
		all.step();
		all.choose(gear ? words('salvage.melt', { item: nameFor(old), left: 100 }) : 'Copper Bar');
		all.step(0.5);
		const metal = all.scene.children.find((o) => o instanceof Group)!;
		const pieces = metal.children.slice(0, 5) as Mesh<BufferGeometry, ShaderMaterial>[];
		return { ...all, metal, pieces };
	};

	it.each([['ore', false, 1.2], ['ore', false, 3], ['old gear', true, 1.2], ['old gear', true, 3]] as const)('lies on the coals, %s, before the flame for whoever stands there', (_, gear, far) => {
		const { metal, pieces, smith } = melting(gear, far);
		expect([smith.out, metal.visible]).toEqual([true, true]);
		metal.updateMatrixWorld(true);
		const box = new Box3().setFromObject(metal.children[0]);
		for (const p of pieces) box.expandByObject(p);
		// The bed's own middle is so far under the rim.
		const bed = TOP.forge - BED.down;
		let under = -Infinity;
		for (let i = 0; i < COALS.count; i++) if (COALS.getX(i) > box.min.x && COALS.getX(i) < box.max.x && COALS.getZ(i) > box.min.z && COALS.getZ(i) < box.max.z) under = Math.max(under, bed + COALS.getY(i));
		expect(box.min.y).toBeGreaterThan(under - 0.011);
		expect(box.min.y).toBeLessThan(under + 0.03);
		expect(box.min.z).toBeGreaterThan(0.28);
		expect(box.max.z).toBeLessThan(BED.r);
	});

	it('shows by its colour how hot it is', () => {
		const { game, pieces, smith, step } = melting(true);
		const { uTint, uGlow } = pieces[0].material.uniforms;
		const seen = () => ({ heat: smith.work!.heat, red: (uTint.value as Color).r, glow: uGlow.value as number });
		const cool = seen();
		while (smith.work!.heat < smith.work!.band.low + 0.02) {
			smith.strikes = true;
			step();
		}
		const hot = seen();
		expect(hot.heat).toBeGreaterThan(cool.heat);
		expect(hot.red).toBeGreaterThan(cool.red + 0.2);
		expect(hot.glow).toBeGreaterThan(cool.glow);
		expect(game.forge.heat).toBe(hot.heat);
	});

	it('is told of by its own name in every language', () => {
		const { smith } = melting(true);
		expect(smith.says[0][1]).toBe(words('prompts.smith_bellows', { what: nameFor(old) }));
		expect(melting(false).smith.says[0][1]).toBe(words('prompts.smith_bellows', { what: gloss(action('smithing', 'smelt-copper-bar').name) }));
		const files = import.meta.glob<Record<string, string>>('../said/*.json', { eager: true, import: 'default' });
		expect(Object.keys(files).length).toBeGreaterThan(3);
		for (const [file, said] of Object.entries(files)) for (const a of salvages('smithing')) expect(said[itemdb[a.inputs![0].item_ref as Ref].name], `${file} ${a.ref}`).toBeDefined();
	});
});

describe('the smithy', () => {
	it('has its list stay open from wherever it can be asked for', () => {
		const { smith, step } = at('forge', 0, 0.89 + 2.1);
		step();
		smith.asks = true;
		step(0.5);
		expect(smith.talk).not.toBeNull();
	});

	it('is not begun with while the hand is at something else', () => {
		const { game, smith, pack, step, choose, hands } = at('forge', 0);
		pack.add('copper-ore', 1);
		step();
		smith.asks = true;
		step();
		Object.assign(game, { swapping: true });
		smith.answers = 1;
		step();
		expect([smith.out, smith.talk, hands.works]).toEqual([false, null, null]);
	});

	it('puts what there is no room for at the feet', () => {
		const { smith, pack, step, choose } = at('forge', 0);
		pack.add('copper-ore', 2);
		while (pack.fits('iron-sword')) pack.add('iron-sword');
		while (pack.fits('potion')) pack.add('potion');
		while (pack.fits('emerald')) pack.add('emerald');
		step();
		choose('Copper Bar');
		for (let t = 0; t < 30 && smith.work; t += DT) {
			if (smith.work.heat < 0.66) smith.strikes = true;
			step();
		}
		expect([pack.count('copper-ore'), pack.count('copper-bar'), pack.thrown]).toEqual([1, 0, [{ ref: 'copper-bar', count: 1 }]]);
	});
});

describe('the anvil', () => {
	it('is out of reach from further off, which costs nothing', () => {
		const { smith, pack, step, choose } = at('anvil', 14, 2);
		pack.add('iron-bar', 2);
		step();
		choose('Iron Sword');
		step(3);
		smith.strikes = true;
		step(1);
		expect(smith.work).toMatchObject({ done: 0, flaws: 0 });
	});

	it('has a blow count that was begun while the metal was hot, and the fire wait for its end', () => {
		const { smith, pack, step, choose } = at('anvil', 14);
		pack.add('iron-bar', 2);
		step();
		choose('Iron Sword');
		step(1.8);
		while (smith.work!.heat > smith.work!.band.low + 0.01) step();
		smith.strikes = true;
		step(0.1);
		smith.heats = true;
		step(0.5);
		expect(smith.work).toMatchObject({ flaws: 0, heat: 0 });
		expect(smith.work!.done).toBeGreaterThan(0);
	});

	it.each([0.6, 0.95, 1.4])('has the hammer come down on the metal %f m off, and a sword come of it', (far) => {
		const { game, smith, pack, step, look, head, choose } = at('anvil', 14, far);
		pack.add('iron-bar', 2);
		step();
		const swords = pack.count('iron-sword');
		choose('Iron Sword');
		step(3);
		let blows = 0;
		for (let k = 0; k < 40 && smith.work; k++) {
			if (smith.work.heat < smith.work.band.low + 0.05) {
				smith.heats = true;
				step(2);
			}
			// From one end to the other and over again, which never leaves a place two blows under the next.
			const place = k % 5;
			look.x = ((place + 0.5) / 5 - 0.5) * BAR.long;
			const { done, flaws } = smith.work!;
			smith.strikes = true;
			let near = Infinity;
			for (let t = 0; t < 0.9; t += DT) {
				step();
				near = Math.min(near, head().distanceTo(look));
			}
			if (!smith.work || smith.work.done > done || smith.work.flaws > flaws) blows++;
			expect(near, `blow ${k}`).toBeLessThan(0.09);
		}
		step(1);
		expect(blows).toBeGreaterThan(4);
		expect([pack.count('iron-bar'), pack.count('iron-sword'), smith.out, game.leans, game.sink]).toEqual([0, swords + 1, false, 0, 0]);
	});

	it('keeps work that was left as it was', () => {
		const { smith, pack, step, look, choose } = at('anvil', 14);
		pack.add('iron-bar', 2);
		step();
		choose('Iron Sword');
		step(3);
		look.x = -0.4 * BAR.long;
		for (let k = 0; k < 2; k++) {
			smith.strikes = true;
			step(0.9);
		}
		const { done, flaws } = smith.work!;
		expect(done).toBeGreaterThan(0);
		smith.asks = true;
		step(1);
		expect([smith.out, pack.count('iron-bar')]).toEqual([false, 2]);
		choose('Iron Sword');
		step(3);
		expect(smith.work).toMatchObject({ done, flaws });
	});
});
