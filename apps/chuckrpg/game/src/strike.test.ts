import { AnimationClip, BoxGeometry, Matrix4, Mesh, Scene, ShaderMaterial, Vector3 } from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import { Coat } from './blood';
import { Brands } from './brands';
import { Foe, type Blade } from './foe';
import { Hide, type Game } from './game';
import { suffered } from './hurts';
import { swept } from './limbs';
import { professiondb } from './rows';
import { cutAt } from './sever';
import { body } from './skeleton.fixture';
import { Skills, needs, type Skill } from './skill';
import { lodge } from './strike';
import { harder, trains } from './traits';

const stand = () => new Foe(body(), new AnimationClip('idle', 1, []));

describe('a blow of one body on another', () => {
	const across = (y: number, z: number, from: number, to: number) => [from, to].map((x) => ({ base: new Vector3(x, y, z - 0.5), tip: new Vector3(x, y, z + 0.5) })) as [Blade, Blade];
	const follow = (f: Foe) => f.limbs.map((l) => l.follow());

	it('lands on what the blade goes through, however far it goes in a frame', () => {
		const f = stand();
		f.figure.updateMatrixWorld(true);
		const limbs = follow(f);
		for (const name of ['head', 'chest', 'hips', 'thigh_l', 'shin_r']) {
			const l = limbs.find((x) => x.name === name)!;
			const y = (l.a.y + l.b.y) / 2;
			const met = swept(...across(y, 0, 2, -2), 0.02, limbs.filter((x) => x === l))!;
			expect(met.limb.name).toBe(name);
			expect(met.at.y).toBeCloseTo(y, 1);
		}
	});

	it('lands on the first it meets, and on nobody out of its reach or no longer there', () => {
		const f = stand();
		f.figure.updateMatrixWorld(true);
		const arm = f.limbs.find((l) => l.name === 'upperarm_l')!.follow();
		const [y, side] = [(arm.a.y + arm.b.y) / 2, Math.sign(arm.b.x)];
		expect(swept(...across(y, 0, 2 * side, -2 * side), 0.02, follow(f))!.limb.name).toMatch(/_l$/);
		expect(swept(...across(y, 3, 2, -2), 0.02, follow(f))).toBeNull();
		expect(swept(...across(y, 0, 2, 1), 0.02, follow(f))).toBeNull();
		f.lose(cutAt('upperarm_l', 0), new Vector3(1, 0, 0));
		expect(swept(...across(y, 0, 2 * side, -2 * side), 0.02, follow(f))!.limb.name).not.toMatch(/arm_l|hand_l/);
	});
});

describe('a torch beside a sword', () => {
	it('is carried in the left hand, and dropped when that is lost', () => {
		const f = stand();
		const world = new Scene().add(f.figure);
		f.hold({ mesh: new Mesh(new BoxGeometry(0.1, 1, 0.1)), blood: new Coat(8, 8) }, new Matrix4());
		const look = new ShaderMaterial();
		const brands = new Brands(world, f.level, { stick: look, fire: look }, new Matrix4());
		const brand = brands.toss(new Vector3(1, 1.8, 0), new Vector3(0, 1, 0), new Vector3());
		expect(f.spare).toBe('free');
		brands.give(brand, f);
		brands.update(1 / 60);
		expect([f.spare, f.torch, brand.holder, brand.body]).toEqual(['torch', false, f, null]);
		f.lose(cutAt('forearm_l', 0.5), new Vector3(1, 0, 0));
		brands.update(1 / 60);
		expect([f.spare, f.brand, brand.holder]).toEqual([null, null, null]);
		expect(brand.body).not.toBeNull();
		expect(f.item).not.toBeNull();
	});
});

describe('a sword in a hand', () => {
	it('goes where the hand goes, and falls to the floor when the hand is lost', () => {
		const f = stand();
		new Scene().add(f.figure);
		const mesh = new Mesh(new BoxGeometry(0.1, 1, 0.1));
		f.hold({ mesh, blood: new Coat(8, 8) }, new Matrix4().makeTranslation(0, 0.1, 0));
		f.at.set(3, 0, 0);
		f.figure.updateMatrixWorld(true);
		const hand = f.figure.getObjectByName('hand_r')!.getWorldPosition(new Vector3());
		expect(mesh.getWorldPosition(new Vector3()).distanceTo(hand)).toBeCloseTo(0.1, 5);
		f.lose(cutAt('forearm_r', 0.5), new Vector3(1, 0, 0));
		expect(f.item).toBeNull();
		for (let i = 0; i < 120; i++) f.update(1 / 60, new Vector3(0, 1.6, 9));
		const at = mesh.getWorldPosition(new Vector3());
		expect(at.y).toBeLessThan(0.05);
		expect(Math.hypot(at.x - hand.x, at.z - hand.z)).toBeLessThan(0.2);
		expect(Math.abs(new Vector3(0, 1, 0).transformDirection(mesh.matrixWorld).y)).toBeLessThan(0.05);
	});
});

const E = 7;
/** What an arrow of `by` takes from an animal, and what is told of it, for a player with these skills. */
function shot(skills: Skills, pull: number, by: number | null = null): { took: number; told: number } {
	let took = 0;
	Hide[E] = { bones: [], low: 0, high: 1, dead: () => false, hurt: (harm) => void (took += harm) };
	lodge({ skills } as Game, E, new Vector3(), new Vector3(0, 0, -1), pull, by);
	return { took, told: suffered()[0].much };
}

describe('an arrow into an animal', () => {
	afterEach(() => {
		delete Hide[E];
		suffered();
	});

	const agile = (Object.keys(professiondb) as Skill[]).filter((s) => trains(s) === 'agility');
	const deft = new Skills(Object.fromEntries(agile.map((s) => [s, needs(s, 50)])));

	it('takes more by the agility of the player who loosed it, however far it was drawn', () => {
		expect(harder(deft, 'agility')).toBeGreaterThan(1);
		for (const pull of [0, 0.5, 1]) {
			const [plain, more] = [shot(new Skills(), pull), shot(deft, pull)];
			expect(more.took / plain.took).toBeCloseTo(harder(deft, 'agility'), 6);
			expect(more.told / plain.told).toBeCloseTo(harder(deft, 'agility'), 6);
		}
	});

	it('takes what it did from one who has learnt nothing, and gains nothing when a foe loosed it', () => {
		expect([shot(new Skills(), 0).took, shot(new Skills(), 1).took]).toEqual([0.8, 2.6]);
		expect(shot(deft, 1, 3).took).toBe(2.6);
	});
});
