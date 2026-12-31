import { expect, it } from 'vitest';
import { Spares } from './spares';

it('a look is made once for all that have it, and let go of only once nothing has it and others have been left since', () => {
	const [made, freed]: string[][] = [[], []];
	const looks = new Spares<string>(2, (one, name) => void freed.push(`${one} ${name}`));
	const takes = (name: string) => looks.takes(name, () => (made.push(name), name.toUpperCase()));
	expect([takes('a'), takes('a'), takes('b')]).toEqual(['A', 'A', 'B']);
	for (const name of ['a', 'b', 'c', 'd']) {
		if (name > 'b') takes(name);
		looks.leaves(name);
	}
	expect([made, freed], 'one still has a').toEqual([['a', 'b', 'c', 'd'], ['B b']]);
	looks.leaves('a');
	looks.leaves('never had');
	expect(freed).toEqual(['B b', 'C c']);
	takes('d');
	takes('b');
	looks.leaves('b');
	expect([made.slice(4), freed]).toEqual([['b'], ['B b', 'C c']]);
	for (const name of ['e', 'f']) {
		takes(name);
		looks.leaves(name);
	}
	expect(freed, 'd is had').toEqual(['B b', 'C c', 'A a', 'B b']);
});
