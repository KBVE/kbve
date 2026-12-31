import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { describe, expect, it } from 'vitest';
import { Life } from './health';
import { LONG, much, pace, slips, toward } from './roll';

describe('a roll', () => {
	it('goes ahead as a roll, and back or aside as a leap', () => {
		const at = (degrees: number) => toward((degrees * Math.PI) / 180);
		expect([0, 45, -45].map(at)).toEqual(['roll', 'roll', 'roll']);
		expect([at(90), at(-90)]).toEqual(['leap_left', 'leap_right']);
		expect([135, 180, -135, 540].map(at)).toEqual(['leap_back', 'leap_back', 'leap_back', 'leap_back']);
	});

	it('is as fast as a run at first, and no faster at any time, which is all the zone allows', () => {
		const all = Array.from({ length: 20 }, (_, i) => pace((i / 19) * LONG));
		expect(all[0]).toBe(1);
		expect(Math.max(...all)).toBe(1);
		expect(all.at(-1)).toBeLessThan(0.5);
	});

	it('ends as someone stands, with nothing sparing them', () => {
		expect([much(0), much(LONG)]).toEqual([0, 0]);
		expect(much(LONG / 2)).toBe(1);
		expect([slips(0), slips(0.3), slips(LONG)]).toEqual([false, true, false]);
	});

	it('has blows go past them', () => {
		const life = new Life();
		life.slips = true;
		expect(life.hurt(20)).toBe(false);
		expect(life.now).toBe(life.most);
		life.slips = false;
		expect(life.hurt(20)).toBe(true);
	});

	it('has clips that last as long, for bones the character has', async () => {
		const read = (name: string) => new NodeIO().registerExtensions(ALL_EXTENSIONS).read(new URL(`../public/models/${name}.glb`, import.meta.url).pathname);
		const [rolls, character] = await Promise.all([read('rolls'), read('character')]);
		const bones = new Set(character.getRoot().listSkins()[0].listJoints().map((n) => n.getName()));
		const clips = rolls.getRoot().listAnimations();
		expect(clips.map((c) => c.getName()).sort()).toEqual(['leap_back', 'leap_left', 'leap_right', 'roll']);
		for (const clip of clips) {
			expect(clip.listChannels().every((c) => bones.has(c.getTargetNode()!.getName()))).toBe(true);
			expect(clip.listSamplers()[0].getInput()!.getArray()!.at(-1)).toBeGreaterThanOrEqual(LONG);
		}
	});
});
