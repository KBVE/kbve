import { expect, it } from 'vitest';
import zone from '../sim/src/creature.rs?raw';
import { DEN, HAUNT, PROWLS, keeps } from './den';
import { clearance } from './horse';

it('has the first pack at the village on the nights no bandits come, where the zone has it', () => {
	const at = (night: number, hour: number) => keeps(0, night * 24 + hour);
	expect([at(1, 17.9), at(1, 18), at(1, 22.4), at(1, 22.6)].map((p) => p === HAUNT)).toEqual([false, true, true, false]);
	expect(at(0, 19)).toMatchObject(DEN);
	expect(keeps(1, 24 + 19)).not.toBe(HAUNT);
	const told = (name: string) => zone.match(new RegExp(`const ${name}: [^=]+= \\[([^\\]]+)\\]`))![1].split(',').map(Number);
	expect(told('HAUNT')).toEqual([HAUNT.x, HAUNT.z]);
	expect(told('PROWLS')).toEqual([...PROWLS]);
	for (let k = 0; k < 3; k++) expect(clearance({ x: HAUNT.x + Math.sin((k * Math.PI * 2) / 3) * 2.5, z: HAUNT.z + Math.cos((k * Math.PI * 2) / 3) * 2.5 })).toBeGreaterThan(0.35);
});
