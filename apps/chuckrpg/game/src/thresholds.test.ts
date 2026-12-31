import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import GAPS from './gaps.json';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { HAMLET, floor, footing, founded, type Stand } from './valley';
import { place } from './folk';
import { Walker } from './walker';

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));

const RATES = [30, 60, 120, 144];
/** A walk and a run, as parts of a run. */
const PACES = [0.45, 1];
const ASIDE = [-0.2, -0.1, 0, 0.1, 0.2];
const [BEFORE, BEYOND] = [2, 1.5];

const doors = HAMLET.flatMap(({ house }, i) => (PLANS[house as keyof typeof PLANS] as unknown as { doors: number[][] }).doors.map((door, k) => ({ name: `${house} ${i} door ${k}`, i, door, gap: (GAPS as unknown as Record<string, number[][]>)[house][k] })));

it.each(doors)('$name lets in and out whoever walks straight at it, or a little to a side', ({ i, door: [x, z, nx, nz, , sill], gap: [from, to] }) => {
	const at = (along: number, out: number) => place(i, x + nz * along + nx * out, z - nx * along + nz * out);
	const held: string[] = [];
	// `way` is where the door is known by, which people are led to, and is not its middle.
	for (const [mid, asides] of [[(from + to) / 2, ASIDE], [0, [0]]] as const)
		for (const aside of asides)
			for (const inward of [1, -1])
				for (const rate of RATES)
					for (const pace of PACES) {
						const [a, b] = [at(mid + aside, BEFORE * inward), at(mid + aside, -BEYOND * inward)];
						const feet = new Walker(a.x, a.z, footing);
						feet.y = footing.ground(a, 0, floor(i) + sill + 0.5);
						const far = () => Math.hypot(b.x - feet.x, b.z - feet.z);
						for (let t = 0; t < (4 / pace) * rate && far() > 0.5; t++) feet.step(1 / rate, ((b.x - feet.x) / far()) * pace, ((b.z - feet.z) / far()) * pace);
						if (far() > 0.5) held.push(`${(mid + aside).toFixed(2)} aside, ${inward > 0 ? 'in' : 'out'}, ${rate} frames, pace ${pace}: ${far().toFixed(2)} m short`);
					}
	expect(held).toEqual([]);
});
