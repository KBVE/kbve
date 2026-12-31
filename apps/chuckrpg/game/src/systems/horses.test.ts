import { expect, it } from 'vitest';
import { Coat } from '../blood';
import { Bleeds, Hide } from '../game';
import { rig } from '../rig.fixture';
import { LIES_OVER, anew } from './horses';

it('has another horse bear neither the blood, the arrows nor the dead weight of the last', () => {
	const e = 7;
	const coat = new Coat();
	coat.load = 1e-3;
	const hide = (Hide[e] = { bones: [], low: 0, high: 2, dead: () => false, hurt: () => {} });
	Bleeds[e] = { coat, skin: null as never };
	const bulk = { weight: 1e6 };
	anew({ e, bulk });
	expect(bulk.weight).toBeLessThan(10);
	expect(coat.load).toBe(0);
	expect(Hide[e] === hide, 'an arrow holds to the hide it went into').toBe(false);
	delete Hide[e];
	delete Bleeds[e];
});

it('has a horse with every bone its reins lie over', async () => {
	const horse = (await rig('horse')).body();
	for (const [name] of LIES_OVER.flat()) expect(horse.getObjectByName(name), name).toBeTruthy();
});
