import { readFileSync } from 'node:fs';
import { Scene, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import type { Game } from '../game';
import { Haunts, archer } from '../haunts';
import { NAMES, WHOLE } from '../limbs';
import { CUTS } from '../sever';
import { COMES } from '../swing';
import { NOCKED } from '../foe';
import { Warren } from '../warren';
import { Foes, drawn, news } from './foes';
import { Turn } from './turn';

const sim = readFileSync(new URL('../../sim/src/foe.rs', import.meta.url), 'utf8');
const table = (name: string) => sim.match(new RegExp(`const ${name}: [^=]+ = \\[([\\s\\S]*?)\\];`))![1].match(/[\d.]+/g)!.map(Number);

describe('the foes all share', () => {
	it('have the limbs and cuts the zone counts by', () => {
		expect(table('WHOLE')).toEqual([...WHOLE]);
		const cuts = NAMES.flatMap((limb) => {
			const own = CUTS.flatMap((c, n) => (c.limb === limb ? [n] : []));
			return [own[0] ?? 0, own.length];
		});
		expect(table('CUTS')).toEqual(cuts);
	});

	it('have the page know when it last told of a blow', () => {
		const game = { altar: { fought: 9 } } as unknown as Game;
		const sent: Uint8Array[] = [];
		const foes = new Foes(game, { valley: new Scene(), dungeon: new Scene() }, { blow: () => new Uint8Array(1) } as never, (f) => sent.push(f), () => {});
		foes.lord.meets('hall', {} as never, 1);
		(foes.lord as unknown as { here: { beast: { told: (...of: unknown[]) => void } } }).here.beast.told(1, 0, new Vector3(), 0);
		expect([game.altar.fought, sent.length]).toEqual([0, 1]);
	});

	it('are moved by the nearest page, and by no two for long', () => {
		const [a, b] = [new Turn(), new Turn()];
		expect([a.take(0.1, null, 5, 9), b.take(0.1, null, 9, 5)]).toEqual([true, false]);
		expect([a.take(0.1, 'own', 5, 4), b.take(0.1, 'other', 4, 5)]).toEqual([true, false]);
		for (let i = 0; i < 20; i++) a.take(0.1, 'own', 5, 4);
		expect(a.mine).toBe(true);
		expect(a.take(0.1, 'own', 6, 2)).toBe(false);
		expect(a.take(0.1, 'own', 6, 2)).toBe(false);
		expect(b.take(0.1, null, 2, 6)).toBe(true);
		expect(a.take(0.1, 'other', 2, 6)).toBe(false);
	});

	it('are taken up by whoever is there once the nearest does nothing', () => {
		const far = new Turn();
		for (let i = 0; i < 9; i++) expect(far.take(0.1, null, 9, 5)).toBe(false);
		for (let i = 0; i < 3; i++) far.take(0.1, null, 9, 5);
		expect(far.mine).toBe(true);
	});

	it('are let go at once when there is nobody by them', () => {
		const one = new Turn();
		expect(one.take(0.1, null, 5, 9)).toBe(true);
		expect([one.leave(), one.mine]).toEqual([false, false]);
	});

	it('are told of a line each', () => {
		expect(news('anew')).toEqual({ what: 'anew' });
		expect(news('blow\t1,2,0\t7\t0.5\t-1\t1.4')).toEqual({ what: 'blow', foe: '1,2,0', way: new Vector3(0.5, 0, -1), dazes: 1.4 });
		expect(news('fate\t1,2,0\t0\t0\t\t')).toEqual({ what: 'fate', foe: '1,2,0', fate: { dead: false, gone: 0, health: [...WHOLE], taken: new Map() } });
		expect(news('fate\t1,2,0\t1\t3\t0,5\tcoin:4,bow:1')).toMatchObject({ fate: { dead: true, gone: 3, health: [0, 5], taken: new Map([['coin', 4], ['bow', 1]]) } });
		expect(news('forgotten\t1,2,0')).toEqual({ what: 'forgotten', foe: '1,2,0' });
		expect(news('late\t1,2,0\tcoin\t4')).toEqual({ what: 'late', foe: '1,2,0', ref: 'coin', count: 4 });
	});

	it('draw as far as they are seen to', () => {
		expect([drawn(null), drawn(NOCKED), drawn(COMES), drawn(0)]).toEqual([0, 0.5, 0, 0]);
		expect(drawn((NOCKED + COMES) / 2)).toBeCloseTo(0.75);
	});

	it('are not waited for where they were laid out while the zone has them, and live again when it says so', () => {
		const warren = new Warren(3);
		const haunts = new Haunts(warren);
		const first = haunts.next(warren.start, new Set())!;
		expect(haunts.next(warren.start, new Set(), new Map([[first.id, 1]]))?.id).not.toBe(first.id);
		haunts.fall(first.id);
		expect(haunts.next(warren.start, new Set())?.id).not.toBe(first.id);
		haunts.rise(first.id);
		expect(haunts.next(warren.start, new Set())).toEqual(first);
		expect(archer('1,2,h0')).toBe(false);
	});
});
