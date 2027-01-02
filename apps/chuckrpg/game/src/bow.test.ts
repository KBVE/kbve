import { Object3D, ShaderMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Arrows, MOST, type Meets } from './arrows';
import { Archer, DRAWS, LONG, NOCKS, limb, nock } from './bow';
import { ARROW, BOW, BROKEN, Pack, SWORD } from './pack';

const DT = 1 / 60;
/** Holds the string for some seconds, lets go, and says how hard the arrow went and when. */
function shoot(seconds: number): { pull: number; at: number } | null {
	const a = new Archer();
	for (let i = 0; i < 300; i++) {
		const pull = a.update(DT, i * DT < seconds, i === 0);
		if (pull !== null) return { pull, at: i * DT };
	}
	return null;
}

describe('drawing a bow', () => {
	it('looses harder the longer it is held, and even after the shortest press', () => {
		const [tap, half, whole] = [0, NOCKS + DRAWS * 0.4, 3].map((s) => shoot(s)!);
		expect(tap.pull).toBeGreaterThan(0.3);
		expect(half.pull).toBeGreaterThan(tap.pull);
		expect(whole.pull).toBe(1);
		expect(tap.at).toBeGreaterThan(NOCKS);
		expect(whole.at).toBeCloseTo(3, 1);
	});

	it('stays as it is for as long as all stands still, and is let down in it', () => {
		const a = new Archer();
		for (let i = 0; i < 40; i++) a.update(DT, true, i === 0);
		const was = [a.phase, a.pull, a.done];
		expect(was[0]).toBe('draw');
		for (let i = 0; i < 300; i++) expect(a.update(0, true, false)).toBeNull();
		expect([a.phase, a.pull, a.done]).toEqual(was);
		a.stop();
		for (let i = 0; i < 60; i++) expect(a.update(i < 30 ? 0 : DT, false, false)).toBeNull();
		expect(a.phase).toBe('rest');
	});

	it('keeps the arrow when the string is let down, and goes on to the next while it is held', () => {
		const a = new Archer();
		for (let i = 0; i < 60; i++) a.update(DT, true, i === 0);
		expect(a.nocked).toBe(true);
		a.stop();
		expect([a.nocked, a.pull, a.update(DT, false, false)]).toEqual([false, 0, null]);
	});

	it('brings the string back as the limbs bend, without stretching it', () => {
		const half = limb(0).at(-1)!.y;
		let last = nock(0);
		for (let pull = 0.1; pull <= 1.001; pull += 0.1) {
			const [tip, at] = [limb(pull).at(-1)!, nock(pull)];
			expect(at).toBeGreaterThan(last);
			expect(Math.hypot(tip.y, at - tip.z)).toBeCloseTo(half, 6);
			last = at;
		}
		expect(nock(1)).toBeLessThan(LONG);
	});
});

describe('arrows', () => {
	const level = { collide: () => {}, ground: () => 0, struck: () => null } as never;
	/** A wall across the way at z = -5. */
	const wall = (holds: () => boolean): Meets => (_, from, to) => (to.z > -5 ? null : { at: from.clone().lerp(to, (from.z + 5) / (from.z - to.z)), held: { holds } });
	const made = (random = () => 1) => new Arrows(new ShaderMaterial(), level, random);
	const eye = new Vector3(0, 1.6, 0);

	it('sticks with its point in what it hits, near where it was aimed', () => {
		const all = made();
		const a = all.loose(eye, new Vector3(0, 1.6, -5), 1);
		for (let i = 0; i < 60; i++) all.update(DT, wall(() => true), null);
		expect(a.held).not.toBeNull();
		expect(a.at.z).toBeLessThan(-5);
		expect(a.at.z).toBeGreaterThan(-5.1);
		expect(Math.abs(a.at.y - 1.6)).toBeLessThan(0.15);
	});

	it('moves with whom it is in, falls when that is gone, and can be taken only then', () => {
		const all = made();
		const bone = new Object3D();
		bone.position.set(0, 1.6, -5);
		bone.updateMatrixWorld();
		let there = true;
		const a = all.loose(eye, bone.position, 1);
		const on: Meets = (_, from, to) => (to.z > -5 ? null : { at: new Vector3(0, 1.6, -5), held: { bone, holds: () => there, frees: () => false } });
		for (let i = 0; i < 60; i++) all.update(DT, on, null);
		const from = new Vector3().setFromMatrixPosition(a.place);
		bone.position.x = 2;
		bone.updateMatrixWorld();
		all.update(DT, on, { x: 2, z: -4.8 });
		expect(new Vector3().setFromMatrixPosition(a.place).x - from.x).toBeCloseTo(2, 5);
		expect([all.list.length, all.frees(a)]).toEqual([1, false]);
		there = false;
		for (let i = 0; i < 180; i++) all.update(DT, on, null);
		expect(a.at.y).toBeLessThan(0.1);
		expect([all.frees(a), all.take(a), all.take(a), all.list.length]).toEqual([true, true, false, 0]);
	});

	it('break as often as what they hit says, and keep only their front half', () => {
		const hits = (random: () => number) => {
			const all = made(random);
			const a = all.loose(eye, new Vector3(0, 1.6, -5), 1);
			const on: Meets = (_, from, to) => (to.z > -5 ? null : { at: from.clone(), held: { holds: () => true }, breaks: 0.3 });
			for (let i = 0; i < 60; i++) all.update(DT, on, null);
			return { broken: a.broken, off: all.middle(a).distanceTo(a.at) };
		};
		const [whole, broken] = [hits(() => 0.31), hits(() => 0.29)];
		expect([whole.broken, broken.broken]).toEqual([false, true]);
		expect(broken.off).toBeLessThan(whole.off * 0.6);
	});

	it('are never more than there is room for', () => {
		const all = made();
		for (let i = 0; i < MOST + 9; i++) all.loose(eye, new Vector3(0, 1.6, -5), 1);
		expect(all.list.length).toBe(MOST);
	});
});

describe('the bow in the pack', () => {
	it('changes places with the sword and back, and is not dropped as one', () => {
		const p = new Pack();
		expect([p.change(), p.bow]).toEqual(['You have no bow', false]);
		p.add(BOW);
		p.add(ARROW, 60);
		expect([p.change(), p.bow, p.sword, p.count('iron-sword'), p.disarm()]).toEqual([null, true, null, 1, null]);
		expect([p.change(), p.bow, p.sword, p.count(BOW), p.count(ARROW)]).toEqual([null, false, 'iron-sword', 1, 60]);
		p.add('crystal-sword');
		p.change();
		p.change();
		expect(p.worn.by_slot[SWORD].item_ref).toBe('crystal-sword');
	});

	it('gives one good arrow for two broken ones', () => {
		const p = new Pack();
		p.add(BROKEN, 3);
		expect([p.bind(), p.count(BROKEN), p.count(ARROW), p.bind()]).toEqual([true, 1, 1, false]);
	});
});
