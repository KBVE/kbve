import { describe, expect, test } from 'vitest';
import { catalogue, model, takes } from './catalogue';
import { allows, apply, kept, local, none, putId, type Diff } from './ledger';
import { SETS } from './trinkets';
import { HAMLET, STEADS } from './valley';

const houses = [...catalogue().values()];
const food = houses.flatMap((h) => [...h.things.values()].filter((t) => t.ref).map((t) => ({ key: h.key, t })));
const bowl = houses.flatMap((h) => h.slots.filter((s) => takes(h, s.into, s.slot, 'apple')).map((s) => ({ key: h.key, s })))[0];

describe('the catalogue', () => {
	test('every house has a key, and the houses of one kind hold the same things', () => {
		expect(new Set(STEADS).size).toBe(HAMLET.length);
		expect(houses.length).toBe(HAMLET.length);
		const [a, b] = houses.filter((h) => HAMLET[h.at].house === 'viking_medium_house_a');
		expect([...a.things.keys()]).toEqual([...b.things.keys()]);
	});

	test('there is food to take, and somewhere to put it, of every food there is', () => {
		expect(food.length).toBeGreaterThan(30);
		expect(bowl).toBeDefined();
		for (const ref of Object.keys(SETS)) expect(model(ref as keyof typeof SETS), ref).not.toBeNull();
	});

	test('what lies in what holds things knows it', () => {
		const inside = houses.flatMap((h) => [...h.things.values()].filter((t) => t.in !== null));
		expect(inside.length).toBeGreaterThan(5);
		for (const h of houses) for (const t of h.things.values()) if (t.in !== null) expect(h.things.get(t.in)!.holds).toBe(true);
	});

	test('no place is where something already lies', () => {
		for (const h of houses)
			for (const s of h.slots)
				for (const t of h.things.values())
					if (t.in === s.into) expect(s.x > t.min[0] && s.x < t.max[0] && s.z > t.min[2] && s.z < t.max[2], `${h.key} ${t.name}`).toBe(false);
	});
});

describe('the ledger', () => {
	test('a thing is taken once, and comes back', () => {
		const { key, t } = food[0];
		const diff: Diff = none();
		const ledger = local(diff);
		const [a, b] = [ledger.ask({ house: key, take: t.id }), ledger.ask({ house: key, take: t.id })];
		expect(ledger.answers()).toEqual([
			{ no: a, made: true },
			{ no: b, made: false },
		]);
		expect(ledger.heard()).toEqual([{ house: key, take: t.id }]);
		expect(diff.taken[key]).toEqual([t.id]);
		expect(allows(diff, { house: key, back: t.id })).toBe(true);
		apply(diff, { house: key, back: t.id });
		expect(diff.taken[key]).toBeUndefined();
	});

	test('one thing goes in a place, and taking it again leaves nothing', () => {
		const { key, s } = bowl;
		const diff = none();
		const ledger = local(diff);
		const put = { into: s.into, slot: s.slot, ref: 'apple' as const };
		ledger.ask({ house: key, put });
		ledger.ask({ house: key, put: { ...put, ref: 'pear' } });
		expect(ledger.answers().map((a) => a.made)).toEqual([true, false]);
		ledger.ask({ house: key, take: putId(put) });
		expect(ledger.answers()[0].made).toBe(true);
		expect(diff).toEqual(none());
	});

	test('what is not known, or is not food, or is not there, is refused', () => {
		const diff = none();
		const { key, t } = food[0];
		const scenery = [...catalogue().get(key)!.things.values()].find((x) => !x.ref)!;
		expect(allows(diff, { house: 'castle@1', take: t.id })).toBe(false);
		expect(allows(diff, { house: key, take: 12345 })).toBe(false);
		expect(allows(diff, { house: key, take: scenery.id })).toBe(false);
		expect(allows(diff, { house: key, back: t.id })).toBe(false);
		expect(allows(diff, { house: bowl.key, put: { into: bowl.s.into, slot: 99, ref: 'apple' } })).toBe(false);
		expect(allows(diff, { house: bowl.key, put: { into: bowl.s.into, slot: bowl.s.slot, ref: 'iron-sword' } })).toBe(false);
	});

	test('an older save names its houses by their place, and what it put down before places were fixed is left out', () => {
		const diff = kept({ taken: { '1': [5] }, placed: { '1': [{ name: 'apple', x: 0, y: 0, z: 0, yaw: 0 }], [STEADS[2]]: [{ into: 1, slot: 0, ref: 'apple' }] } });
		expect(diff).toEqual({ taken: { [STEADS[1]]: [5] }, placed: { [STEADS[2]]: [{ into: 1, slot: 0, ref: 'apple' }] } });
	});
});
