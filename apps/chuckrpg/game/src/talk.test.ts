import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { recipes } from './craft';
import { paper } from './faces.fixture';
import type { Talk } from './keeper';
import { long } from './letters';
import { Pack, nameFor, type Ref } from './pack';
import { offers, salvages, type Salvager } from './salvage';
import { Skills, needs } from './skill';
import { entry } from './tatters';
import { BESIDES, laid } from './ui';
import { languages, learn, speak, words } from './words';

const SKILLS: Salvager[] = ['smithing', 'leatherworking', 'tailoring'];
/** Pictures from the smallest there is, with how far down a talk's foot is. */
const PICTURES = [[480, 350], [640, 350], [854, 380], [960, 440]];

/** Every line of taking apart, too hard and not, and of making at the same places. */
const lines = (): string[] =>
	[0, 99].flatMap((level) =>
		SKILLS.flatMap((skill) => {
			const game = { pack: new Pack(), skills: new Skills({ [skill]: needs(skill, level) }) };
			const apart = salvages(skill).flatMap((a) => {
				const pack = new Pack();
				pack.add(a.inputs![0].item_ref as Ref);
				return offers({ ...game, pack }, skill, () => {});
			});
			const made = ['forge', 'anvil', 'workbench'].flatMap((at) => recipes(skill, at)).map((a) => entry(game, skill, a, nameFor(a.outputs![0].item_ref), () => {}));
			return [...apart, ...made].map(({ says }) => says);
		}),
	);

describe('the choices of a talk', () => {
	beforeAll(() => void vi.stubGlobal('document', paper()));
	afterAll(() => {
		speak('en');
		vi.unstubAllGlobals();
	});

	it('are in five languages', () => expect(languages.map(({ code }) => code).sort()).toEqual(['en', 'es', 'hi', 'ja', 'pt']));

	it.each(['en', 'es', 'hi', 'ja', 'pt'])('stay in the window, each at its key, in %s', async (code) => {
		speak(code);
		await learn();
		const all = [...new Set(lines())].sort((a, b) => long(b, 13) - long(a, 13));
		expect(all.length).toBeGreaterThan(100);
		for (const [width, foot] of PICTURES)
			for (let i = 0; i < all.length; i += 8) {
				const choices: Talk['choices'] = [...all.slice(i, i + 8).map((says, k): [string, string] => [String(k + 1), says]), ['9', words('talk.smith.more')], ['E', words('talk.leave')]];
				const of = laid({ name: '', line: words('talk.smith.smelt'), choices }, width, foot);
				expect(of.wide).toBeLessThanOrEqual(width - 40);
				expect(of.high, `${width}: ${all[i]}`).toBeLessThanOrEqual(foot);
				expect(of.choices.map(({ key }) => key)).toEqual(choices.map(([key]) => key));
				of.choices.forEach(({ at, lines }, k) => {
					for (const l of lines) expect(long(l, of.size), l).toBeLessThanOrEqual(of.wide - BESIDES);
					expect(lines.join(' ').replace(/\s/g, '')).toBe(choices[k][1].replace(/\s/g, ''));
					const last = at + (lines.length - 1) * of.more;
					expect((of.choices[k + 1]?.at ?? of.high) - last).toBeGreaterThanOrEqual(k + 1 < choices.length ? of.size : 0);
				});
			}
	});

	it('are as they were where they are short', () => {
		const of = laid({ name: '', line: 'Well?', choices: [['1', 'Yes'], ['E', 'Leave']] }, 640, 350);
		expect(of).toMatchObject({ wide: 430, high: 99, size: 13, choices: [{ key: '1', at: 69 }, { key: 'E', at: 89 }] });
	});
});
