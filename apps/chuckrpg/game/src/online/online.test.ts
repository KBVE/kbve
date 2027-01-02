import { claim } from '../claims';
import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import { shown } from '../belongings';
import { BOW, SWORD, kind, slot } from '../pack';
import { Walker } from '../walker';
import { catalogue } from '../catalogue';
import { DAY, MORNING } from '../clock';
import { putId } from '../ledger';
import { GATES } from '../valley';
import { baked } from './baked';
import { Asked } from '../asked';
import { Common } from './common';
import { Gates } from './gates';
import { Herd } from './herd';
import { Link } from './link';
import { Marks } from './marks';
import { Warren } from '../warren';
import { member } from './online';
import { Own } from './own';
import { Clock, DAWN, FIELDS, Track, about, hears, heeds, hour, nears, plays, told, type Known, type Seen } from './track';
import { KNOWS, HZ, safe, type Zone } from './zone';
import { Teller, piled, told as owned } from './teller';
import type { Ref } from '../pack';
import { PAGE, Tally, tally, type Deed } from '../tally';
import { Pack } from '../pack';
import { Skills } from '../skill';

const seen = (x: number, yaw = 0): Seen => ({ x, y: 0, z: 0, yaw, pitch: 0, air: false, riding: false, blows: 0, step: 0, guarding: false, sheathed: true, shots: 0, drawn: 0, act: 0, acts: 0, hurts: 0, dead: false, below: false, string: 0, tugs: false, spell: 0, minion: false, whole: true });
const how = { yaw: 0, pitch: 0, blows: 0, step: 0, guarding: false, sheathed: true, shots: 0, drawn: 0, act: 0, acts: 0, hurts: 0, dead: false, string: 0, tugs: false, spell: 0, minion: false };
const HINT = 'run node bake/valley.mjs in apps/chuckrpg/game, then the zone and the wasm have to be built again';

describe('the zone', () => {
	it('walks on the valley as it is', () => {
		const { valley, walks, houses, gates, steads, begun } = baked();
		const had = (name: string) => readFileSync(new URL(`../../sim/${name}`, import.meta.url));
		expect(Buffer.compare(Buffer.from(valley), had('src/valley.bin')), HINT).toBe(0);
		expect(steads === had('src/steads.txt').toString(), HINT).toBe(true);
		expect(houses === readFileSync(new URL('../../zone/src/houses.json', import.meta.url)).toString(), HINT).toBe(true);
		expect(gates === readFileSync(new URL('../../zone/src/gates.json', import.meta.url)).toString(), HINT).toBe(true);
		// Two kinds of processor do not round their last digits alike.
		const NUMBER = /-?\d+(\.\d+)?(e-?\d+)?/g;
		for (const [is, name] of [[walks, 'walks.json'], [begun, 'begun.txt']]) {
			const [now, was] = [is, had(`tests/${name}`).toString()].map((all) => ({ words: all.replace(NUMBER, '#'), numbers: all.match(NUMBER)!.map(Number) }));
			expect(now.words === was.words, HINT).toBe(true);
			expect(now.numbers.reduce((most, v, i) => Math.max(most, Math.abs(v - was.numbers[i])), 0), HINT).toBeLessThan(0.002);
		}
	});
});

describe('the doors of the barrows', () => {
	const make = () => {
		const [here, there, sent] = [new Map<string, number>(), new Map<number, number>(), [] as number[][]];
		const warren = { swung: (p: { id: string }) => here.get(p.id) ?? 0, swing: (p: { id: string }, way: number) => void here.set(p.id, way) };
		const zone = { swung: (i: number) => there.get(i) ?? 0, gate: (i: number, way: number) => (sent.push([i, way]), there.set(i, way), new Uint8Array(1)) };
		return { gates: new Gates(GATES, warren, zone, () => {}), here, there, sent };
	};
	const { id } = GATES[1];

	it('are told of once when moved here, and moved when moved elsewhere', () => {
		const { gates, here, there, sent } = make();
		here.set(id, 1);
		gates.tell();
		gates.tell();
		gates.hear();
		expect([sent, here.get(id)]).toEqual([[[1, 1]], 1]);
		there.set(1, 0);
		gates.hear();
		gates.tell();
		expect([sent.length, here.get(id)]).toEqual([1, 0]);
	});

	it('that were opened from within a barrow stay open on coming out, and the rest are as the zone has them', () => {
		const { gates, here, there, sent } = make();
		here.set(id, -1);
		there.set(0, 1);
		gates.hear();
		expect([sent, here.get(id), here.get(GATES[0].id)]).toEqual([[[1, -1]], -1, 1]);
	});
});

describe('what was done in the dungeon', () => {
	const make = (had: [string, number][] = []) => {
		const warren = new Warren(3);
		const { props } = warren.block(0, 0);
		const [first, second] = props.filter((p) => p.kind === 'crate' || p.kind === 'barrel' || p.kind === 'vase' || p.kind === 'jug');
		if (had.length) warren.restore({ ...warren.keep(), blows: had }, warren.start);
		const [lines, sent]: [string[], unknown[][]] = [[], []];
		const zone = { marks: () => lines.splice(0), mark: (id: string, kind: number, value: number) => (sent.push([id, kind, value]), new Uint8Array(1)) };
		return { warren, first, second, lines, sent, marks: new Marks(warren, zone, () => {}, warren.marks()) };
	};
	const whole = (warren: Warren, id: string) => !warren.marks().some((m) => m.id === id);

	it('is told of once, and done here when others do it', () => {
		const { first, second, lines, marks, sent, warren } = make();
		const broke: string[] = [];
		warren.wrecked = (p) => broke.push(p.id);
		warren.smash(first);
		marks.tell();
		marks.tell();
		expect(sent).toEqual([[first.id, 1, 1]]);
		lines.push(`1\t9\t${second.id}`, '5\t1\tput 0 abc\t1\t2\t3', '9\t1\tx');
		marks.hear();
		marks.tell();
		expect([broke, warren.standing(second), warren.hung.map(({ id, y }) => [id, y]), sent.length]).toEqual([[second.id], false, [['put 0 abc', 2]], 1]);
		lines.push('5\t0\tput 0 abc');
		marks.hear();
		expect(warren.hung).toEqual([]);
	});

	it('is as the zone has it on joining, but for what was done here meanwhile', () => {
		const { first, second } = make();
		const { lines, marks, sent, warren } = make([[first.id, 9]]);
		const mended: string[] = [];
		warren.mended = (block) => mended.push(block);
		warren.smash(second);
		lines.push('anew');
		marks.hear();
		expect([whole(warren, first.id), whole(warren, second.id), mended]).toEqual([true, false, ['0,0']]);
		marks.tell();
		expect(sent).toEqual([[second.id, 1, 1]]);
	});

	it('is full again for the tally where nothing is laid out', () => {
		const { lines, marks } = make();
		const renews = vi.spyOn(tally, 'renews');
		lines.push('1\t3\t40,2,5');
		marks.hear();
		expect(renews).not.toHaveBeenCalled();
		lines.push('1\t0\t40,2,5');
		marks.hear();
		expect(renews.mock.calls).toEqual([['prop', '40,2']]);
		renews.mockRestore();
	});

	it('leaves the more blows of two, and doors as they were last moved', () => {
		const { first, lines, marks, sent, warren } = make();
		warren.smash(first);
		warren.swing({ id: '0,0,9' }, 1);
		lines.push(`1\t9\t${first.id}`, '2\t-1\t0,0,9');
		marks.hear();
		expect(warren.marks().map(({ value }) => value)).toEqual([9, 1]);
		marks.tell();
		expect(sent).toEqual([['0,0,9', 2, 1]]);
	});
});

describe('the creatures of the zone', () => {
	const make = () => {
		const [told, bites, sent] = [{ now: [] as number[] }, [] as number[], [] as unknown[][]];
		const zone = { creatures: () => Float64Array.from(told.now), bites: () => Float64Array.from(bites.splice(0)), strike: (...all: unknown[]) => (sent.push(all), new Uint8Array(1)) };
		return { told, bites, sent, herd: new Herd(zone, () => {}, 30) };
	};
	const wolf = (id: number, x: number, does = 5, begun = 1, yaw = 0) => [id, 1, x, 0, 0, yaw, 0.5, does, begun];

	it('are shown between two snapshots, at the pace they go', () => {
		const { herd, told } = make();
		told.now = wolf(2, 0);
		herd.hear(10);
		told.now = wolf(2, 0.3);
		herd.hear(12);
		expect(herd.at(2, 11)).toMatchObject({ kind: 'timber-wolf', x: 0.15, does: 'hunt', left: 0.5 });
		expect(herd.at(2, 11)!.pace).toBeCloseTo(4.5);
		expect(herd.at(2, 99)).toMatchObject({ x: 0.3, pace: 0 });
		told.now = [];
		herd.hear(14);
		expect([herd.ids, herd.at(2, 14)]).toEqual([[], null]);
	});

	it('that this page does not know are left out', () => {
		const { herd, told } = make();
		told.now = [...wolf(1, 0, 99), ...wolf(2, 0), 3, 77, 0, 0, 0, 0, 1, 1, 1];
		herd.hear(1);
		expect(herd.ids).toEqual([2]);
	});

	it('have those of the village who are hurt beside them, and none before the zone has told of any', () => {
		const { herd, sent, told } = make();
		expect(herd.folk).toBeNull();
		told.now = [...wolf(2, 0), 1001, 2, 0, 0, 0, 0, 0.5, 1, 1, 1002, 2, 0, 0, 0, 0, 0, 15, 1, 1003, 2, 0, 0, 0, 0, 0, 16, 1];
		herd.hear(1);
		expect(herd.ids).toEqual([2]);
		expect([...herd.folk!]).toEqual([[1, { left: 0.5, down: false, abed: false }], [2, { left: 0, down: true, abed: false }], [3, { left: 0, down: true, abed: true }]]);
		herd.harm(1, 0.25);
		expect(sent).toEqual([[1001, 10, false]]);
		told.now = [];
		herd.hear(3);
		expect(herd.folk!.size).toBe(0);
		herd.clear();
		expect(herd.folk).toBeNull();
	});

	it('bite once for each time they are told to', () => {
		const { bites, herd, sent } = make();
		bites.push(1, -1, 3.9, 0, 1, 2, 7, 5.4, 1, 0);
		herd.bitten();
		expect(herd.takes()).toEqual([{ by: 1, who: null, harm: 3.9, way: { x: 0, z: 1 } }, { by: 2, who: 7, harm: 5.4, way: { x: 1, z: 0 } }]);
		expect(herd.takes()).toEqual([]);
		herd.strike(2, 4, true);
		expect(sent).toEqual([[2, 4, true]]);
	});
});

describe('what is in the houses', () => {
	const inn = [...catalogue().values()].find((h) => h.key.startsWith('inn'))!;
	const apple = [...inn.things.values()].find((t) => t.ref)!.id;
	const { into, slot } = inn.slots[0];
	const make = () => {
		const [lines, sent]: [string[], unknown[][]] = [[], []];
		const say = (...all: unknown[]) => (sent.push(all), new Uint8Array(1));
		const common = new Common({ take: say, put: say, things: () => lines.splice(0) }, () => {});
		return { common, lines, sent };
	};

	it('changes when the zone says so, and not before', () => {
		const { common, lines, sent } = make();
		const no = common.ask({ house: inn.key, take: apple });
		expect(sent).toEqual([[no, inn.key, apple]]);
		common.hear();
		expect([common.diff.taken, common.answers()]).toEqual([{}, []]);
		lines.push(`take\t${inn.key}\t${apple}`, `yes\t${no}`, `yes\t${no}`, 'no\t99');
		common.hear();
		expect(common.diff.taken).toEqual({ [inn.key]: [apple] });
		expect(common.answers()).toEqual([{ no, made: true }]);
		expect(common.heard()).toEqual([{ house: inn.key, take: apple }]);
	});

	it('is told anew on joining, and comes back', () => {
		const { common, lines } = make();
		lines.push(`take\t${inn.key}\t${apple}`, 'anew', `put\t${inn.key}\t${into}\t${slot}\tpear`);
		common.hear();
		expect(common.diff).toEqual({ taken: {}, placed: { [inn.key]: [{ into, slot, ref: 'pear' }] } });
		lines.push(`back\t${inn.key}\t${putId({ into, slot })}`);
		common.hear();
		expect(common.diff).toEqual({ taken: {}, placed: {} });
	});

	it('gives what grows wild to who was told yes, and to nobody once the line is gone', () => {
		const { common, lines, sent } = make();
		const news: string[] = [];
		const game = { arbiter: common as Common | null, apart: false, pack: { news } } as unknown as Parameters<typeof claim>[0];
		const got: [string, boolean][] = [];
		for (const id of ['pick s1,2', 'pick s1,3', 'pick s1,4']) claim(game, id, (made) => got.push([id, made]));
		expect([sent.map(([, id]) => id), got]).toEqual([['pick s1,2', 'pick s1,3', 'pick s1,4'], []]);
		const [a, b] = sent.map(([no]) => no);
		lines.push(`no\t${b}`, `yes\t${a}`, `yes\t${a}`);
		common.hear();
		expect(got).toEqual([['pick s1,3', false], ['pick s1,2', true]]);
		common.parts();
		common.parts();
		expect(got.slice(2)).toEqual([['pick s1,4', false]]);
		Object.assign(game, { arbiter: null, apart: true });
		claim(game, 'pick s1,5', (made) => got.push(['cut off', made]));
		game.apart = false;
		claim(game, 'pick s1,5', (made) => got.push(['alone', made]));
		expect(got.slice(3)).toEqual([['cut off', false], ['alone', true]]);
		expect([news.length, common.answers()]).toEqual([3, []]);
	});

	it('is not changed by what this page does not know', () => {
		const { common, lines } = make();
		lines.push('take\tnowhere@1\t5', `take\t${inn.key}\tx`, `put\t${inn.key}\t${into}\t${slot}\tiron-sword`, `put\t${inn.key}`, 'dance', '');
		common.hear();
		expect([common.diff, common.heard()]).toEqual([{ taken: {}, placed: {} }, []]);
	});

	it('is neither had nor lost while the answer to it is on its way', () => {
		const { common, lines } = make();
		const [pack, food] = [new Pack(), 'apple' as const];
		const asked = new Asked(pack);
		pack.add(food, 2);
		const put = { house: inn.key, put: { into, slot, ref: food } };
		const [had, there] = [() => pack.count(food), () => (asked.hears(common), had())];
		asked.ask(common, put, food);
		asked.ask(common, put, food);
		asked.ask(common, { house: inn.key, take: apple }, food);
		expect([had(), asked.kept.length]).toEqual([1, 2]);
		lines.push('no\t1', 'yes\t2');
		common.hear();
		expect([there(), asked.kept]).toEqual([3, []]);
	});

	it('is settled by how the houses are, once the line that would have answered is gone', () => {
		const food = 'apple' as const;
		for (const done of [true, false])
			for (const reloads of [true, false]) {
				const [pack, line, next] = [new Pack(), make(), make()];
				pack.add(food, 1);
				const page = new Asked(pack);
				page.ask(line.common, { house: inn.key, put: { into, slot, ref: food } }, food);
				page.ask(line.common, { house: inn.key, take: apple }, food);
				page.parts();
				expect(pack.count(food), 'until then nobody knows').toBe(0);
				const asked = reloads ? new Asked(pack, page.kept) : page;
				next.lines.push('anew', ...(done ? [`put\t${inn.key}\t${into}\t${slot}\t${food}`, `take\t${inn.key}\t${apple}`] : []));
				next.common.hear();
				asked.settles(next.common.diff);
				expect([pack.count(food), asked.kept], 'the one had for the one put, or that one back').toEqual([1, []]);
			}
	});
});

describe('others', () => {
	it('are read from the flat list', () => {
		const [[id, one], [other, ally]] = told([7, 0, 1, 2, 3, 0.5, 0.1, 1, 0, 4, 2, 0, 1, 5, 0.75, 2, 9, 3, 0, 1, 12.5, 1, 21, 1, 1, 7, 13, 6, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1]);
		expect([id, one.x, one.z, one.air, one.riding, one.blows, one.sheathed, one.shots, one.drawn]).toEqual(['7/0', 1, 3, true, false, 4, true, 5, 0.75]);
		expect([one.string, one.tugs, one.spell, one.minion, ally.string, ally.tugs, ally.spell, ally.minion]).toEqual([12.5, true, 21, true, 0, false, 0, false]);
		expect([one.act, one.acts, one.hurts, one.dead, one.below, ally.dead]).toEqual([2, 9, 3, false, true, true]);
		expect([other, ally.x, ally.riding, plays(id), plays(other)]).toEqual(['7/13', 6, true, true, false]);
	});

	it('are all known by where they are, and those who only go with a player by that too, until the line is lost', () => {
		const [player, companion, wolf] = [{ x: 1 }, { x: 2 }, { x: 3 }];
		const drawn = new Map([['7/0', { of: { at: player } }], ['7/13', { of: { at: companion } }], ['8/2', { of: { at: wolf } }]]);
		const game: { fellows: { x: number }[]; trains: { x: number }[] } = { fellows: [], trains: [] };
		heeds(game, drawn);
		expect(game.fellows).toEqual([player, companion, wolf]);
		expect(game.trains).toEqual([companion, wolf]);
		expect(game.trains[0]).toBe(companion);
		drawn.clear();
		heeds(game, drawn);
		expect(game).toEqual({ fellows: [], trains: [] });
	});

	it('gather a spell only between two moments that both have it', () => {
		const track = new Track();
		track.hear(0, { ...seen(0), spell: 1 });
		track.hear(2, { ...seen(0), spell: 0, drawn: 1 });
		track.hear(4, { ...seen(0), spell: 1 });
		track.hear(6, { ...seen(0), spell: 1, drawn: 1 });
		expect([track.at(1).seen.drawn, track.at(5).seen.drawn]).toEqual([0, 0.5]);
	});

	it('do nothing at once as they are first told of in full, but only what they do from then on', () => {
		const known = new Map<string, Known>();
		const does = { blows: 37, shots: 4, acts: 9, hurts: 2, yaw: 1 };
		const dot = { ...seen(2), whole: false };
		for (const tick of [30, 60]) hears(known, tick, [['7/0', dot], ['8/0', dot]]);
		expect(known.get('7/0')).toEqual({ seen: dot, track: null });
		for (const tick of [62, 64, 66, 68]) hears(known, tick, [['7/0', { ...seen(0), ...does, blows: tick < 68 ? 37 : 38 }], ['8/0', dot]]);
		const { track } = known.get('7/0')!;
		// The moment that is shown is before the first of these at first.
		for (let now = 58; now < 68; now += 0.5) expect(track!.at(now).seen).toMatchObject(does);
		expect(track!.at(68).seen.blows).toBe(38);
		hears(known, 70, [['7/0', dot]]);
		expect([...known]).toEqual([['7/0', { seen: dot, track: null }]]);
		hears(known, 72, [['7/0', { ...seen(0), ...does }]]);
		expect(known.get('7/0')!.track!.at(69).seen).toMatchObject(does);
	});

	it('are as wide and in the order that the wasm has them', () => {
		const rust = readFileSync(new URL('../../client/src/web.rs', import.meta.url), 'utf8');
		const [, wide, body] = /^fn seen\([^{]*\[f64; (\d+)\] \{([\s\S]*?)^\}/m.exec(rust)!;
		expect(Number(wide)).toBe(FIELDS);
		const order = [...body.matchAll(/^ {8}(?:u8::from\()?(?:(?:pose|foot)\.)?(\w+)\)?\.into\(\),$/gm)].map(([, name]) => name);
		expect(order.length).toBe(FIELDS);
		const [[, one]] = told(order.map((_, i) => i + 1));
		for (const [name, value] of Object.entries(one)) expect([name, value]).toEqual([name, typeof value === 'boolean' ? true : order.indexOf(name) + 1]);
	});

	it('are known by what the zone has of them, allies too', () => {
		expect(member('7\t0\tann\tbandit\t0\trecurve-bow\tblue-dress,long-cloak')).toMatchObject(['7/0', { name: 'ann', look: { held: BOW, worn: ['blue-dress', 'long-cloak'] } }]);
		expect(member('7\t13\t\tskeleton\t6\t\t')).toMatchObject(['7/13', { name: '', look: { kind: 'skeleton', gone: 6, held: '', worn: [] } }]);
	});

	it('have the same hour, and a day as long as one alone', () => {
		expect(hour(0)).toBe(MORNING);
		expect(hour(DAY * HZ) - hour(0)).toBeCloseTo(24);
		expect(DAWN / 1000).toBe(Number(readFileSync(new URL('../../zone/src/server.rs', import.meta.url), 'utf8').match(/const DAWN: u64 = ([\d_]+)/)![1].replaceAll('_', '')));
		expect(about(DAWN + 60_000)).toBeCloseTo(hour(60 * HZ));
		expect(about(0)).toBe(MORNING);
	});

	it('hold their bow drawn until they let go', () => {
		const t = new Track();
		[0.6, 0.8, 0].forEach((drawn, i) => t.hear(10 + i * 2, { ...seen(0), drawn, shots: drawn ? 0 : 1 }));
		expect(t.at(11).seen.drawn).toBeCloseTo(0.7);
		expect(t.at(13).seen).toMatchObject({ drawn: 0.8, shots: 0 });
		expect(t.at(14).seen).toMatchObject({ drawn: 0, shots: 1 });
	});

	it('are shown between two snapshots, the short way round', () => {
		const t = new Track();
		t.hear(10, seen(0, 3));
		t.hear(12, seen(1, -3));
		const { seen: at, vx } = t.at(11);
		expect(at.x).toBeCloseTo(0.5);
		expect(Math.cos(at.yaw)).toBeCloseTo(-1);
		expect(vx).toBeCloseTo(0.5);
		expect(t.at(99)).toEqual({ seen: seen(1, -3), vx: 0, vz: 0 });
		expect(t.at(1).seen.x).toBe(0);
	});

	it('who were put somewhere do not slide there', () => {
		const t = new Track();
		t.hear(10, seen(0));
		t.hear(12, seen(50));
		expect(t.at(11)).toMatchObject({ seen: { x: 50 }, vx: 0 });
	});

	it('are shown at an even pace though snapshots come in bursts', () => {
		const c = new Clock();
		expect(c.told).toBe(false);
		expect([nears(20, 20.5, 0.1) < 20.1, nears(20, 30, 0.1)]).toEqual([true, 30]);
		let [tick, was, most, least] = [0, 0, 0, Infinity];
		for (let f = 0; f < 600; f++) {
			if (f % 12 === 0) for (let i = 0; i < 3; i++) c.hear((tick += 2));
			c.update(1 / 60, 30);
			if (f > 300) [most, least] = [Math.max(most, c.now - was), Math.min(least, c.now - was)];
			was = c.now;
		}
		expect(least).toBeGreaterThan(0.3);
		expect(most).toBeLessThan(0.7);
	});
});

/** A zone with nothing in it but flat ground. */
function flat() {
	const at = { x: 0, y: 0, z: 0 };
	const asked: string[] = [];
	const faced: number[] = [];
	const zone = {
		me: () => new Float32Array([at.x, at.y, at.z, 0, 0]),
		walk: (x: number, z: number, yaw: number) => {
			asked.push('walk');
			faced.push(yaw);
			[at.x, at.z] = [at.x + (x * 3.2) / 30, at.z + (z * 3.2) / 30];
			return new Uint8Array(1);
		},
		ride: (x: number, y: number, z: number, yaw: number) => {
			asked.push('ride');
			faced.push(yaw);
			Object.assign(at, { x, y, z });
			return new Uint8Array(1);
		},
	};
	return { at, asked, faced, own: new Own(zone, () => {}, (_, dx, dz) => [dx, dz], () => 0) };
}

describe('the player', () => {
	it('goes evenly at any frame rate', () => {
		for (const fps of [24, 60, 144]) {
			const { own } = flat();
			const feet = new Walker(0, 0);
			const steps: number[] = [];
			for (let f = 0; f < fps * 2; f++) {
				const was = feet.x;
				own.walk(feet, 1 / fps, 1, 0, false, how);
				if (f > fps / 4) steps.push(feet.x - was);
			}
			for (const s of steps) expect(s).toBeCloseTo(3.2 / fps, 4);
		}
	});

	it('faces the zone within one turn, however often they have turned round', () => {
		const { asked, faced, own } = flat();
		const feet = new Walker(0, 0);
		for (const yaw of [12_000, -105.6]) {
			faced.length = 0;
			for (let f = 0; f < 10; f++) own.walk(feet, 1 / 30, 1, 0, false, { ...how, yaw });
			for (let f = 0; f < 10; f++) own.lies(1 / 30, { ...how, yaw });
			for (let f = 0; f < 10; f++) own.carried(feet, 1 / 30, { ...how, yaw });
			expect(faced.length).toBeGreaterThan(20);
			for (const now of faced) {
				expect(Math.abs(now)).toBeLessThanOrEqual(Math.PI);
				expect(Math.cos(now - yaw)).toBeCloseTo(1);
			}
		}
		expect(asked).toContain('ride');
	});

	it('is eased to where the zone has them rather than put there', () => {
		const { at, own } = flat();
		const feet = new Walker(0, 0);
		for (let f = 0; f < 60; f++) own.walk(feet, 1 / 60, 0, 0, false, how);
		at.x = 0.5;
		own.heard();
		own.walk(feet, 1 / 60, 0, 0, false, how);
		expect(feet.x).toBeLessThan(0.1);
		for (let f = 0; f < 60; f++) own.walk(feet, 1 / 60, 0, 0, false, how);
		expect(feet.x).toBeCloseTo(0.5, 2);
	});

	it('tells the zone when something else has moved them, once', () => {
		const { at, asked, own } = flat();
		const feet = new Walker(0, 0);
		for (let f = 0; f < 10; f++) own.walk(feet, 1 / 60, 0, 0, false, how);
		feet.x = 2;
		asked.length = 0;
		for (let f = 0; f < 10; f++) own.walk(feet, 1 / 60, 0, 0, false, how);
		expect([at.x, feet.x]).toEqual([2, 2]);
		expect(asked.filter((a) => a === 'ride')).toHaveLength(1);
	});

	it('is where the zone let them in, however little the page knows of the floor there', () => {
		const { at, asked, own } = flat();
		for (const how_far of [0, 0.5, 1.5]) {
			Object.assign(at, { x: 1, y: 6.56, z: 2 });
			asked.length = 0;
			own.reset();
			own.asks({ x: 1, y: 6.56, z: 2 });
			const feet = Object.assign(new Walker(1 + how_far, 2), { y: 3 });
			for (let f = 0; f < 120; f++) own.walk(feet, 1 / 60, 0, 0, false, how);
			// Who went off meanwhile is where they are.
			const off = how_far > 1;
			expect(asked.filter((a) => a === 'ride')).toHaveLength(off ? 1 : 0);
			expect(at).toEqual(off ? { x: 2.5, y: 3, z: 2 } : { x: 1, y: 6.56, z: 2 });
			expect([feet.x, feet.y]).toEqual([expect.closeTo(at.x, 3), expect.closeTo(at.y, 3)]);
		}
	});
});

describe('the line', () => {
	it('is spoken the same by the page, its client and the zone', () => {
		for (const at of ['../../client/src/predict.rs', '../../zone/src/hub.rs']) {
			const rust = readFileSync(new URL(at, import.meta.url)).toString();
			expect(Number(/^pub const KNOWS: u32 = (\d+);$/m.exec(rust)?.[1]), at).toBe(KNOWS);
		}
	});

	const make = (token: string | (() => Promise<string>) = '') => {
		const sockets: { readyState: 1; binaryType: BinaryType; send: () => void; close: () => void; onopen: any; onmessage: any; onclose: any }[] = [];
		const heard: number[][] = [];
		const knows = { now: KNOWS };
		const zone = { knows: () => knows.now, hear: () => new Float64Array(heard.shift()!), join: () => new Uint8Array(1), plays: (...who: number[]) => plays.push(who), part: () => {} } as unknown as Zone;
		const plays: number[][] = [];
		const news: string[] = [];
		const link = new Link('ws://x', zone, async () => ({ name: 'a', token: typeof token === 'string' ? token : await token() }), () => {
			sockets.push({ readyState: 1, binaryType: 'blob', send: () => {}, close: () => {}, onopen: null, onmessage: null, onclose: null });
			return sockets.at(-1)!;
		});
		link.onnews = (n) => news.push(n);
		const say = (what: number[]) => {
			heard.push(what);
			sockets.at(-1)!.onmessage({ data: new ArrayBuffer(1) });
		};
		return { sockets, news, link, say, plays, knows };
	};
	const from = () => ({ x: 0, y: 0, z: 0, below: false, look: { worn: [], held: '', allies: [] } });
	const soon = () => new Promise((go) => setTimeout(go, 0));

	it('is there with the first snapshot, and tried again once lost', async () => {
		const { sockets, news, link, say } = make();
		link.enter(from);
		await soon();
		say([1, 4]);
		expect(link.on).toBe(false);
		say([2, 0, 8]);
		expect(link.on).toBe(true);
		sockets[0].onclose();
		expect([link.on, news]).toEqual([false, ['on', 'lost']]);
		await new Promise((go) => setTimeout(go, 1100));
		expect(sockets).toHaveLength(2);
		link.leave();
	});

	it('tells once that nobody answers, and goes on trying', async () => {
		const { sockets, news, link } = make();
		link.enter(from);
		await soon();
		sockets[0].onclose();
		await new Promise((go) => setTimeout(go, 1100));
		sockets[1].onclose();
		expect([sockets.length, news]).toEqual([2, ['lost']]);
		link.leave();
	});

	it('asks again where one who is signed in was turned away, and forgets all it was told', async () => {
		const { sockets, news, link, say } = make('token');
		let gone = 0;
		link.ongone = () => gone++;
		link.enter(from);
		await soon();
		say([3, 1]);
		await new Promise((go) => setTimeout(go, 1100));
		expect([sockets.length, news, gone]).toEqual([2, [], 1]);
		link.leave();
	});

	it('tells a zone that knows less nothing of a character, and asks again after a wait; a guest plays on', async () => {
		const { knows, link, news, say, sockets } = make('token');
		let welcomes = 0;
		link.onwelcome = () => welcomes++;
		knows.now = KNOWS - 1;
		link.enter(from, { slot: 0, page: 9 });
		await soon();
		say([1, 4]);
		expect([welcomes, link.on, news]).toEqual([0, false, ['lost']]);
		await new Promise((go) => setTimeout(go, 1100));
		expect(sockets).toHaveLength(2);
		knows.now = KNOWS;
		say([1, 4]);
		expect(welcomes).toBe(1);
		link.leave();
		knows.now = 0;
		link.enter(from);
		await soon();
		say([1, 4]);
		expect(welcomes).toBe(2);
		link.leave();
	});

	it('tells whose character it is for each time, and nobody\'s for a guest', async () => {
		const { link, plays, sockets } = make('token');
		link.enter(from, { slot: 2, page: 9 });
		await soon();
		sockets[0].onopen();
		link.leave();
		link.enter(from);
		await soon();
		sockets[1].onopen();
		expect(plays).toEqual([[2, 9], [-1, 0]]);
		link.leave();
	});

	it('is let go of for good once the account plays elsewhere', async () => {
		const { sockets, news, link, say } = make('token');
		link.enter(from, { slot: 0, page: 9 });
		await soon();
		say([2, 0, 8]);
		say([3, 4]);
		await new Promise((go) => setTimeout(go, 1100));
		expect([sockets.length, news]).toEqual([1, ['on', 'elsewhere']]);
	});

	it('gives an account up only when it has no token left, and not at once', async () => {
		vi.useFakeTimers();
		try {
			for (const [token, last, more] of [['', ['out'], 0], ['token', ['sign_in'], 1]] as const) {
				const { sockets, news, link, say } = make(token);
				link.enter(from, { slot: 0, page: 9 });
				for (let i = 0; i < 5; i++) {
					await vi.advanceTimersByTimeAsync(i && 1000 * 2 ** (i - 1));
					expect([sockets.length, news]).toEqual([i + 1, []]);
					say([3, 1]);
				}
				expect(news).toEqual(last);
				await vi.advanceTimersByTimeAsync(40_000);
				expect(sockets.length).toBe(5 + more);
				link.leave();
			}
		} finally {
			vi.useRealTimers();
		}
	});

	it('takes neither lost lines nor a token that could not be renewed for being signed out', async () => {
		vi.useFakeTimers();
		try {
			let token: string | null = null;
			const { sockets, news, link, say } = make(async () => {
				if (token === null) throw new Error('no answer');
				return token;
			});
			link.enter(from, { slot: 0, page: 9 });
			await vi.advanceTimersByTimeAsync(200_000);
			expect([sockets.length, news]).toEqual([0, ['lost']]);
			token = '';
			await vi.advanceTimersByTimeAsync(30_000);
			for (let i = 0; i < 4; i++) {
				say([3, 1]);
				expect(news, 'refused once is not yet out').toEqual(['lost']);
				await vi.advanceTimersByTimeAsync(30_000);
			}
			say([3, 1]);
			expect(news).toEqual(['lost', 'out']);
			link.leave();
		} finally {
			vi.useRealTimers();
		}
	});

	it('is opened again sooner for a player who stands still for it, and at once when there is a network', async () => {
		vi.useFakeTimers();
		try {
			const { sockets, link } = make('token');
			link.enter(from, { slot: 0, page: 9 });
			await vi.advanceTimersByTimeAsync(0);
			sockets[0].onclose();
			await vi.advanceTimersByTimeAsync(250);
			expect(sockets).toHaveLength(2);
			for (let i = 0; i < 8; i++) {
				sockets.at(-1)!.onclose();
				await vi.advanceTimersByTimeAsync(3000);
				expect(sockets).toHaveLength(3 + i);
			}
			sockets.at(-1)!.onclose();
			link.wakes();
			await vi.advanceTimersByTimeAsync(0);
			expect(sockets).toHaveLength(11);
			// One that hangs is let go of for a new one, and there is only ever one.
			link.wakes();
			await vi.advanceTimersByTimeAsync(0);
			expect([sockets.length, sockets[10].onclose]).toEqual([12, null]);
			await vi.advanceTimersByTimeAsync(60_000);
			expect(sockets).toHaveLength(12);
			link.leave();
			link.wakes();
			await vi.advanceTimersByTimeAsync(60_000);
			expect(sockets).toHaveLength(12);
		} finally {
			vi.useRealTimers();
		}
	});

	it('that nothing comes by any more is taken for lost, for an account\'s character', async () => {
		for (const plays of [{ slot: 0, page: 9 }, null]) {
			const { news, link, say } = make('token');
			link.enter(from, plays);
			await soon();
			for (let i = 0; i < 9; i++) link.waits(1);
			say([2, 0, 8]);
			for (let i = 0; i < 40; i++) {
				link.waits(0.5);
				if (i % 4 === 3 && i < 30) say([2, 0, 8]);
			}
			expect([link.on, news]).toEqual(plays ? [false, ['on', 'lost']] : [true, ['on']]);
			link.leave();
		}
	});

	it('does not ask again where it was told to sign in, and is not opened after it was left', async () => {
		const { sockets, news, link, say } = make();
		link.enter(from);
		await soon();
		say([3, 1]);
		await new Promise((go) => setTimeout(go, 1100));
		expect([sockets.length, news]).toEqual([1, ['sign_in']]);
		link.enter(from);
		link.leave();
		await soon();
		expect(sockets).toHaveLength(1);
	});
});

describe('the address', () => {
	it('is never one a token would go to in the clear', () => {
		expect([safe('', false), safe(undefined, false), safe('ws://x/ws', false), safe('wss://x/ws', false)]).toEqual([null, null, null, 'wss://x/ws']);
		expect(safe('', true)).toMatch(/127\.0\.0\.1/);
	});
});

describe('what others hold', () => {
	it('may be nothing, or nothing there is', () => {
		for (const ref of ['', 'zzz', 'constructor']) expect(kind(ref) && slot(ref)).not.toBe(SWORD);
		expect(shown(['', 'zzz', 'constructor'])).toEqual([]);
	});
});

describe('an account\'s character', () => {
	const make = (owes: Deed[] = []) => {
		const [lines, sent]: [string[], unknown[][]] = [[], []];
		const zone = {
			deed: (...[page, seq, kind, , refs, changes, , , from, to, heap, piles]: Parameters<Zone['deed']>) => (sent.push([page, seq, kind, refs.map((ref, i) => `${ref}:${changes[i]}`).join(), ...(from || to ? [from, to] : []), ...(heap ? [heap] : []), ...(piles ? [piles] : [])]), new Uint8Array(1)),
			vitals: (...all: number[]) => (sent.push(['vitals', ...all]), new Uint8Array(1)),
			owns: () => lines.splice(0),
		};
		const [tally, pack] = [new Tally(), new Pack()];
		tally.opens({ pack, skills: new Skills() }, owes);
		const teller = new Teller(zone, () => {}, tally);
		const finds = (count: number) => {
			pack.add('coin', count);
			tally.tick(1);
		};
		return { lines, sent, tally, pack, teller, finds, deeds: () => sent.filter(([what]) => what !== 'vitals') };
	};
	const well = { health: 100, energy: 50, mana: 20 };
	const old = (seq: number): Deed => ({ page: 7, seq, kind: 'used', by: '', changes: [['potion', -1]], learnt: [] });

	it('names the piles that a deed lays, finds or has lost', () => {
		const of = (seq: number, kind: Deed['kind'], by: number, parts: Pick<Deed, 'lain' | 'again' | 'gone'>): Deed => ({ page: 7, seq, kind, by: '', changes: by ? [['potion', by]] : [], learnt: [], ...parts });
		const { deeds, teller } = make([of(1, 'laid', -3, { lain: [['7.1', 'potion', 3]] }), of(2, 'found', 1, { again: [['7.1', 'potion', 1]] }), of(3, 'used', 0, { gone: [['7.1', 'potion', 2]] })]);
		teller.begins();
		teller.tick(0.1, well);
		expect(deeds()).toEqual([[7, 1, 6, 'potion:-3', '7.1>potion:3:0::'], [7, 2, 1, 'potion:1', '7.1>potion:1:0::'], [7, 3, 2, '', '7.1>potion:2:0::']]);
	});

	it('is told of in order: what is owed first, that of an earlier page as such, and all of it again on a new line', () => {
		const { deeds, finds, lines, sent, teller } = make([old(3), old(4)]);
		finds(5);
		teller.begins();
		finds(6);
		teller.tick(0.1, well);
		const all = [[7, 3, 2, 'potion:-1'], [7, 4, 2, 'potion:-1'], [0, 1, 1, 'coin:5'], [0, 2, 1, 'coin:6']];
		expect(deeds()).toEqual(all);
		teller.ends();
		finds(7);
		teller.tick(0.1, well);
		expect(deeds()).toHaveLength(4);
		sent.length = 0;
		teller.begins();
		teller.tick(0.1, well);
		expect(deeds(), 'what went before waits for the sheet').toEqual([]);
		lines.push(`${PAGE}\t0\t\t0\t1\tcoin:0\t\t`);
		teller.hears();
		teller.tick(0.1, well);
		expect(deeds()).toEqual([...all, [0, 3, 1, 'coin:7']]);
	});

	it('tells the zone the same of a deed with the mark of a browser as of one without', () => {
		const pile: Deed['lain'] = [['7.1', 'potion', 1]];
		const went = [{}, { filed: 1 as const }].map((mark) => {
			const sent: unknown[][] = [];
			const zone = { deed: (...all: unknown[]) => (sent.push(all), new Uint8Array(1)), vitals: () => new Uint8Array(1), owns: () => [`${PAGE}\t0\t\t0\t1\t\t\t`] } as unknown as Zone;
			const tally = new Tally();
			tally.opens({ pack: new Pack(), skills: new Skills() }, [{ ...old(3), ...mark }, { ...old(4), kind: 'laid', lain: pile, ...mark }]);
			const teller = new Teller(zone, () => {}, tally);
			teller.begins();
			teller.hears();
			teller.tick(0.1, well);
			return sent;
		});
		expect(went[0]).toHaveLength(2);
		expect(went[1]).toEqual(went[0]);
	});

	it('keeps what is owed from a zone that knows less, and tells the next that knows as much once', async () => {
		vi.useFakeTimers();
		try {
			const { deeds, finds, lines, tally, teller } = make([old(3)]);
			const knows = { now: KNOWS - 1 };
			const heard: number[][] = [];
			const sockets: { readyState: 1; binaryType: BinaryType; send: () => void; close: () => void; onopen: any; onmessage: any; onclose: any }[] = [];
			const zone = { knows: () => knows.now, hear: () => new Float64Array(heard.shift()!), part: () => {} } as unknown as Zone;
			const link = new Link('ws://x', zone, async () => ({ name: 'a', token: 'token' }), () => {
				sockets.push({ readyState: 1, binaryType: 'blob', send: () => {}, close: () => {}, onopen: null, onmessage: null, onclose: null });
				return sockets.at(-1)!;
			});
			link.onwelcome = () => teller.begins();
			link.ongone = () => teller.ends();
			link.onown = () => void teller.hears();
			const say = (...what: number[]) => {
				heard.push(what);
				sockets.at(-1)!.onmessage({ data: new ArrayBuffer(1) });
				teller.tick(1, well);
			};
			finds(5);
			link.enter(() => ({ x: 0, y: 0, z: 0, below: false, look: { worn: [], held: '', allies: [] } }), { slot: 0, page: PAGE });
			await vi.advanceTimersByTimeAsync(0);
			for (const wait of [1000, 2000]) {
				say(1, 4);
				finds(6);
				await vi.advanceTimersByTimeAsync(wait);
			}
			expect([sockets.length, deeds()], 'it is asked again and told nothing').toEqual([3, []]);
			expect(tally.owes().map(({ page, seq }) => [page, seq])).toEqual([[7, 3], [PAGE, 1]]);

			knows.now = KNOWS;
			say(1, 4);
			say(2, 0, 8);
			teller.tick(1, well);
			const all = [[7, 3, 2, 'potion:-1'], [0, 1, 1, 'coin:17']];
			expect(deeds()).toEqual(all);
			lines.push('7\t3\t\t3\t1000', `${PAGE}\t1\t\t1\t1000`);
			say(5);
			expect(tally.owes()).toEqual([]);
			sockets.at(-1)!.onclose();
			await vi.advanceTimersByTimeAsync(1000);
			say(1, 4);
			expect([sockets.length, deeds()], 'what is on its disk does not go again').toEqual([4, all]);
			link.leave();
		} finally {
			vi.useRealTimers();
		}
	});

	it('is told of with where things were taken from, and that again after a restart', () => {
		const chest = { kind: 'prop', id: '0,0,3' } as const;
		const { deeds, pack, tally, teller } = make([{ ...old(3), kind: 'moved', changes: [['coin', 2]], from: { kind: 'foe', id: '1,2,0' } }]);
		tally.deed('moved', '', () => pack.add('coin', 4), { ...chest, most: { coin: 4 } });
		teller.begins();
		teller.tick(0.1, well);
		expect(deeds()).toEqual([[7, 3, 7, 'coin:2', 'source\t2\t1,2,0', ''], [0, 1, 7, 'coin:4', 'source\t1\t0,0,3', '']]);
	});

	it('is told of with what it lays on the ground and takes off it', () => {
		const items = [{ ref: 'iron-sword' as const, count: 1, wear: 3.6, sigil: 'sigil-of-the-edge' as const }, { ref: 'old-polaroid' as const, count: 1, print: 0 }];
		const { deeds, teller } = make([
			{ ...old(3), kind: 'laid', changes: [['iron-sword', -1], ['old-polaroid', -1]], heap: { at: [1.5, 0, -2], below: true, items } },
			{ ...old(4), kind: 'moved', changes: [['old-polaroid', 1]], from: { kind: 'lying', id: '', page: 7, seq: 3, number: 2 }, to: { kind: 'bag', id: 'ally 0' } },
			{ ...old(5), kind: 'moved', changes: [['coin', 1]], from: { kind: 'lying', id: '4503599627370496', page: 0, seq: 0, number: 1 } },
		]);
		teller.begins();
		teller.tick(0.1, well);
		expect(deeds()).toEqual([
			[7, 3, 6, 'iron-sword:-1,old-polaroid:-1', '', 'lying\t0\t0\t0\t0', '1\t1.5\t0\t-2\tiron-sword:1:4::sigil-of-the-edge;old-polaroid:1:0:0:'],
			[7, 4, 7, 'old-polaroid:1', 'lying\t0\t7\t3\t2', 'bag\tally 0'],
			[7, 5, 7, 'coin:1', 'lying\t4503599627370496\t0\t0\t1', ''],
		]);
		expect(owned('5\t9\t\t6\t1\tcoin:1\t\t\t\tiron-sword:1:4::sigil-of-the-edge,old-polaroid:1:0:0:').sheet!.taken).toEqual([{ item: 'iron-sword', count: 1, wear: 4, sigil: 'sigil-of-the-edge' }, { item: 'old-polaroid', count: 1, wear: 0, print: 0 }]);
	});

	it('is told of no faster than the zone listens, with none left out', () => {
		const { deeds, teller } = make(Array.from({ length: 60 }, (_, i) => old(i + 1)));
		teller.begins();
		teller.tick(0, well);
		expect(deeds()).toHaveLength(20);
		for (let i = 0; i < 40; i++) teller.tick(0.1, well);
		expect(deeds().map(([, seq]) => seq)).toEqual(Array.from({ length: 60 }, (_, i) => i + 1));
	});

	it('is put right by what the zone says, and is safe once that is on its disk', () => {
		const { deeds, finds, lines, pack, sent, tally, teller } = make([old(3)]);
		teller.begins();
		finds(5);
		lines.push('7\t3\t\t3\t1000', `${PAGE}\t1\t\t0\t1000`);
		expect([teller.hears(), tally.owes().map(({ page, seq }) => [page, seq])], 'heard is not yet written').toEqual([false, [[PAGE, 1]]]);
		teller.ends();
		teller.begins();
		sent.length = 0;
		teller.tick(0.1, well);
		expect(deeds()).toEqual([[0, 1, 1, 'coin:5']]);
		lines.push(`${PAGE}\t1\t1\t1\t2000\tiron-sword:1,coin:2\tmining:12\t90,50,20`);
		expect([teller.hears(), pack.count('coin'), tally.owes()]).toEqual([true, 2, []]);
	});

	it('is read from a line as the wasm writes it', () => {
		expect(owned('5\t9\t7,8\t6\t1700000000000')).toEqual({ page: 5, ack: 9, refused: [7, 8], kept: 6, kept_ms: 1.7e12 });
		expect(owned('5\t9\t\t6\t1\tcoin:12\t\t')).toEqual({ page: 5, ack: 9, refused: [], kept: 6, kept_ms: 1, sheet: { have: { coin: 12 }, skills: {}, vitals: null, piles: [] } });
		expect(owned('5\t9\t\t6\t1\t\tmining:3\t1,2.5,3').sheet).toEqual({ have: {}, skills: { mining: 3 }, vitals: { health: 1, energy: 2.5, mana: 3 }, piles: [] });
		expect(owned('5\t9\t\t6\t1\t\t\t\t\t\t\t7.2>coin:2:0::;iron-sword:1:4:3:sigil-of-the-edge|8.1>arrow:1:0::').sheet!.piles).toEqual([
			{ page: 7, number: 2, items: [{ item: 'coin', count: 2, wear: 0 }, { item: 'iron-sword', count: 1, wear: 4, print: 3, sigil: 'sigil-of-the-edge' }] },
			{ page: 8, number: 1, items: [{ item: 'arrow', count: 1, wear: 0 }] },
		]);
		expect(piled([['7.2', 'coin', 2], ['8.1', 'arrow', 1], ['7.2', 'iron-sword', 1, { wear: 4.2, print: 3, sigil: 'sigil-of-the-edge' as Ref }]])).toBe('7.2>coin:2:0::;iron-sword:1:4:3:sigil-of-the-edge|8.1>arrow:1:0::');
	});

	it('tells how it is when that changes, and at most twice a second', () => {
		const { sent, teller } = make();
		teller.begins();
		for (let i = 0; i < 20; i++) teller.tick(0.1, { ...well, health: 100 - i });
		expect(sent.length).toBeGreaterThan(2);
		expect(sent.length).toBeLessThanOrEqual(5);
		sent.length = 0;
		for (let i = 0; i < 20; i++) teller.tick(0.1, { ...well, health: 81 });
		expect(sent.length).toBeLessThanOrEqual(1);
	});
});

describe('who plays online', () => {
	it('is every account, and a guest unless they would be alone', async () => {
		vi.resetModules();
		vi.doMock('./zone', () => ({ offers: true, DEV: false, HZ: 30, SERVER: 'wss://x' }));
		try {
			const [{ joins }, { settings }, { belongs }] = [await import('./online'), await import('../settings'), await import('../save')];
			const all = [null, 'ann'].flatMap((of) => [false, true].map((alone) => (belongs(of, null), (settings.alone = alone), joins())));
			expect(all).toEqual([true, false, true, true]);
			belongs(null, null);
		} finally {
			vi.doUnmock('./zone');
		}
	});
});
