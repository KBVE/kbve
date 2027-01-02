import { beforeEach, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { kept, pends } from '../roster';
import { belongs } from '../save';
import { settings } from '../settings';
import { online } from './online';
import { parted } from './parted';

/** Has whatever is asked of it, and does nothing. */
const all: never = new Proxy(function () {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === Symbol.iterator ? () => [].values() : name === 'then' ? undefined : all), apply: () => all, construct: () => all, set: () => true }) as never;
type Line = { on: boolean; ongone: () => void; onnews: (news: string) => void; froms: (() => object)[]; left: number };
const { fails, lines } = vi.hoisted(() => ({ fails: [] as (() => void)[], lines: [] as Line[] }));
vi.mock('./link', () => ({
	Link: class {
		on = false;
		ongone = () => {};
		froms: object[] = [];
		left = 0;
		constructor() {
			lines.push(this as never);
		}
		leave() {
			this.left++;
			this.on = false;
			this.ongone();
		}
		enter(from: object) {
			this.froms.push(from);
		}
		send() {}
		waits() {
			fails.shift()?.();
		}
		wakes() {}
	},
}));
vi.mock('./zone', async (was) => ({ ...(await was<object>()), offers: true, fetches: async () => {}, zone: async () => all }));
vi.mock('../account', async (was) => ({ ...(await was<object>()), token: async () => 'theirs' }));
vi.mock('./acts', async (was) => ({ ...(await was<object>()), acts: () => () => ({}) }));
vi.mock('./band', () => ({ band: () => [], goes: () => [], looks: () => [], pack: () => [] }));
vi.mock('./barter');
vi.mock('./cage');
vi.mock('./foes');
vi.mock('./gates');
vi.mock('./herd');
vi.mock('./marks');
vi.mock('./own');
vi.mock('./teller');
vi.stubGlobal('document', all);

beforeEach(() => {
	lines.length = 0;
	belongs(null);
	Object.assign(kept, { parts: null, halted: null, stale: false, line: null, changed: vi.fn() });
	settings.alone = false;
});

async function plays(slot: number | null) {
	const news: string[] = [];
	const parts = { feet: { x: 1, y: 3, z: 2 }, due: null, outside: true, realm: { in: false }, life: { dead: null, now: 5, most: 5 }, slot, seed: 3, flies: null, rides: true, pack: { worn: { by_slot: {} }, news }, warren: { marks: () => [] }, lies: { valley: all, dungeon: all } };
	const game = new Proxy(parts, { get: (of, name) => (name in of ? of[name as keyof typeof of] : all), set: (of, name, now) => ((of as Record<PropertyKey, unknown>)[name] = now, true) }) as unknown as Game;
	const { pass } = online(game, all);
	const goes = (seconds: number) => {
		for (let t = 0; t < seconds - 1e-6; t += 0.05) pass(0.05);
		return kept.parts;
	};
	pass(0);
	await vi.waitFor(() => {
		pass(0);
		expect(lines[0]?.froms).toHaveLength(1);
	});
	const [line] = lines;
	const comes = () => {
		line.on = true;
		line.onnews('on');
	};
	const drops = () => {
		line.on = false;
		line.ongone();
		line.onnews('lost');
	};
	return { comes, drops, game: parts, goes, line, news };
}

it('an account\'s character stands still from the moment the line is gone until it is back, however long that is', async () => {
	belongs('ann');
	const { comes, drops, goes, line, news } = await plays(0);
	expect([goes(0.5), pends()]).toEqual(['blink', true]);
	expect(goes(4)).toBe('joins');
	comes();
	expect([goes(0.05), pends()]).toEqual([null, false]);
	const where = line.froms[0]();
	for (const [seconds, why] of [[0.5, 'blink'], [2, 'rejoins'], [29, 'rejoins'], [300, 'long']] as const) {
		drops();
		expect([goes(seconds), pends()], `${seconds} s`).toEqual([why, true]);
		expect(line.froms.at(-1)!()).toEqual(where);
		comes();
		expect([goes(0.05), pends(), kept.halted]).toEqual([null, false, null]);
	}
	expect(news.filter((n) => n !== 'You are playing online'), 'and is never told that they play on').toEqual([]);
});

it('a doorway is no lost line, unless it takes long', async () => {
	belongs('ann');
	const { comes, game, goes } = await plays(0);
	comes();
	goes(0.05);
	game.outside = false;
	game.seed = 0x6b627665;
	expect(goes(0.9)).toBeNull();
	expect(goes(0.3)).toBe('rejoins');
	comes();
	expect(goes(0.05)).toBeNull();
});

it('a page of another release and a full valley stand still too, and say why', async () => {
	belongs('ann');
	const { comes, goes, line } = await plays(0);
	line.onnews('full');
	expect(goes(2)).toBe('full');
	comes();
	expect(goes(0.05)).toBeNull();
	line.on = false;
	line.onnews('old');
	expect([goes(0.05), goes(60), pends()]).toEqual(['old', 'old', true]);
});

it('is tried anew where something went wrong here', async () => {
	belongs('ann');
	const { comes, goes, line } = await plays(0);
	comes();
	goes(0.05);
	vi.useFakeTimers();
	vi.spyOn(console, 'error').mockImplementation(() => {});
	try {
		fails.push(() => {
			throw new Error('of this page');
		});
		expect(goes(2)).toBe('rejoins');
		expect(line.froms).toHaveLength(1);
		await vi.advanceTimersByTimeAsync(5000);
		goes(0.05);
		expect(line.froms).toHaveLength(2);
		comes();
		expect(goes(0.05)).toBeNull();
	} finally {
		vi.useRealTimers();
	}
});

it('a guest never stands still for it', async () => {
	const { comes, drops, goes, news } = await plays(0);
	expect(goes(40)).toBeNull();
	comes();
	goes(0.05);
	drops();
	expect([goes(300), pends()]).toEqual([null, false]);
	expect(news).toContain('Playing offline: the others cannot be reached');
});

it('nothing is told of a moment', () => {
	const of = { on: false, door: false, ever: true, full: true, old: false };
	expect([0, 0.99, 1].map((away) => parted({ ...of, away }))).toEqual(['blink', 'blink', 'full']);
});
