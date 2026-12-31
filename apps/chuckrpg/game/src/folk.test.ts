import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { FOLK, INN, LANE, RIDES, Walk, apart, door, guide, hitch, later, outdoors, post, refuge, route, says, struckDown, task, type Rider } from './folk';
import { GIRTH } from './foe';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { kind } from './pack';
import { mounted, ride } from './ride';
import { SEEKS, Seek, Turns } from './search';
import { HAMLET, floor, footing, founded, ground, type Stand } from './valley';

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));

/** How many steps someone may be let through a doorstep in. */
const NUDGE = 5;
/** How long someone may be within 0.2 m of one place on their way, and of where they stand before a bed or a seat they get no nearer to, in seconds. */
const [LEANS, SETTLES] = [0.8, 1.5];

/** Every change of place in someone's day, as pairs. */
const moves = FOLK.flatMap((v) => {
	const day = Array.from({ length: 96 }, (_, i) => post(v, i / 4));
	return day.flatMap((to, i) => {
		const from = day[(i + 95) % 96];
		return from === to ? [] : [{ v, from, to, at: `${v.id} at ${i / 4}` }];
	});
});

it('everyone has something to do at every hour, something to say, and clothes there are', () => {
	for (const v of FOLK) {
		for (let h = 0; h < 48; h++) expect(task(v, h)).toBe(task(v, h + 24));
		for (const t of ['greet', 'chatter', 'asleep'] as const) for (const roll of [0, 0.5, 1]) expect(says(v, t, roll)).toMatch(/^[^{]+$/);
		for (const ref of v.wears) expect(kind(ref), ref).toBeTruthy();
		const abed = Array.from({ length: 24 }, (_, h) => h).filter((h) => task(v, h) === 'sleep');
		expect(abed.length, `${v.id} sleeps`).toBeGreaterThan(5);
		for (const h of abed) expect(post(v, h).pose, `${v.id} sleeps in a bed`).toBe('lie');
	}
});

it('nobody has the same bed, or the same place in the square', () => {
	for (const hour of [2, 17.75, 18]) {
		const all = FOLK.map((v) => post(v, hour));
		all.forEach((a, i) => all.slice(i + 1).forEach((b) => expect(apart(a, b)).toBeGreaterThan(0.6)));
	}
});

it('those of the farm, with no green near, are at home when others meet', () => {
	for (const [id, hour] of [['farmer', 19.5], ['post-rider', 18]] as const) {
		const v = FOLK.find((f) => f.id === id)!;
		expect(task(v, hour)).toBe('square');
		expect(post(v, hour).house, id).toBe(v.home);
	}
});

it.each([[[-0.1]], [[-0.1, 1]]])('no place counts as passed by what was walked before the one ahead of it, with %j to come', (xs) => {
	const rest = xs.map((x) => ({ x, z: 0 }));
	const walk = new Walk([{ x: 0.36, z: 0 }, ...rest]);
	walk.step({ x: 0, z: 0 }, 0, 0.1);
	expect(walk.step({ x: 0.39, z: 0 }, 0, 0.1)!.x).toBeLessThan(0);
	expect(walk.way).toEqual(rest);
});

it.each([[2, 30], [2, 60], [2, 120], [2, 144], [3.9, 10], [3.9, 144]])('everyone gets to each place of their day on foot at %d m a second and %d frames, and leans on nothing on their way', (pace, rate) => {
	const lost: string[] = [];
	for (const { v, from, to, at: when } of moves) {
		if (v.horse !== undefined && apart(from, to) > RIDES) continue;
		const walk = new Walk(route(from, from.house, to));
		const at = { x: from.x, z: from.z };
		let y = from.house === undefined ? ground(at) : floor(from.house) + 0.02;
		let was = { ...at, t: 0 };
		let on = walk.step(at, y, 0);
		for (let t = 0; on && t < rate * 240; t++) {
			if (apart(at, was) > 0.2) was = { ...at, t };
			if (on.through || t - was.t > (walk.way.length > 1 ? LEANS : SETTLES) * rate) {
				lost.push(`${when} held at ${at.x.toFixed(2)},${at.z.toFixed(2)},${y.toFixed(2)} for ${walk.way.slice(0, 2).map((p) => `${p.x.toFixed(2)},${p.z.toFixed(2)}`).join(' ')} from ${from.pose} ${from.house} to ${to.pose} ${to.house}`);
				break;
			}
			[at.x, at.z] = [at.x + (on.x * pace) / rate, at.z + (on.z * pace) / rate];
			footing.collide(at, GIRTH, y);
			y = footing.ground(at, GIRTH, y);
			on = walk.step(at, y, 1 / rate);
		}
		if (on) lost.push(`${when}: ${walk.way.length} left, ${apart(at, to).toFixed(1)} m off, by ${at.x.toFixed(1)},${at.z.toFixed(1)}`);
	}
	expect(lost).toEqual([]);
});

it('the post rider rides from the farm to the village and back', () => {
	const v = FOLK.find((f) => f.horse !== undefined)!;
	const trips = moves.filter((m) => m.v === v && apart(m.from, m.to) > RIDES);
	expect(trips.length).toBeGreaterThanOrEqual(4);
	for (const { from, to, at: when } of trips) {
		const start = hitch(from);
		const end = hitch(to);
		const rider: Rider = { horse: v.id, up: true, way: outdoors(start, end, LANE.horse), nearest: Infinity, stuck: 0 };
		const h = { ...start };
		const r = mounted(0);
		let t = 0;
		for (; rider.way.length && t < 400; t += 1 / 30) {
			ride(r, 1 / 30, guide(rider, h, r, 1 / 30));
			[h.x, h.z] = [h.x + (Math.sin(r.yaw) * r.speed) / 30, h.z + (Math.cos(r.yaw) * r.speed) / 30];
			footing.collide(h, 0.7);
		}
		expect(apart(h, end), when).toBeLessThan(2);
		// Before the next thing the day asks of them.
		expect(t, when).toBeLessThan(200);
	}
});

it('whoever is out runs to a house, within a few seconds and not past what they run from', () => {
	const lost: string[] = [];
	for (const v of FOLK)
		for (let h = 0; h < 24; h += 0.75) {
			const from = post(v, h);
			if (from.house !== undefined) continue;
			for (let a = 0; a < 8; a++) {
				const threat = { x: from.x + Math.sin((a * Math.PI) / 4) * 12, z: from.z + Math.cos((a * Math.PI) / 4) * 12 };
				const to = refuge(v, from, threat);
				const { outside } = door(to.house!);
				// The woodcutter's has no door, and what is between them and all others is fought.
				if (!v.fights && apart(from, outside) > apart(threat, outside) + 4) lost.push(`${v.id} at ${h} runs past`);
				const walk = new Walk(route(from, undefined, to));
				const at = { x: from.x, z: from.z };
				let y = ground(at);
				let forced = 0;
				let t = 0;
				for (let on = walk.step(at, y, 0); on && t < 30; t += 1 / 30) {
					if (on.through) forced++;
					[at.x, at.z] = [at.x + (on.x * 3.9) / 30, at.z + (on.z * 3.9) / 30];
					if (!on.through) footing.collide(at, GIRTH, y);
					y = footing.ground(at, GIRTH, y);
					on = walk.step(at, y, 1 / 30);
				}
				if (t >= 30 || forced > NUDGE) lost.push(`${v.id} at ${h} from ${a}: ${t.toFixed(0)} s, ${forced} forced, to ${to.house}`);
			}
		}
	expect([...new Set(lost)]).toEqual([]);
});

it('one who was struck down is well by the next day', () => {
	for (let h = 30; h < 54; h += 0.5) {
		const { until, to } = struckDown(FOLK[0], h);
		expect(to.pose).toBe('lie');
		expect(until % 24).toBe(5);
		expect(until - h).toBeGreaterThanOrEqual(6);
		expect(until - h).toBeLessThanOrEqual(30);
	}
});

it('the inn has a keeper in it at every hour, each for twelve, and one is there before the other goes', () => {
	const keepers = FOLK.filter((v) => v.row === 'innkeeper');
	const on = (h: number) => keepers.filter((v) => post(v, h).house === INN && task(v, h) === 'work');
	for (let h = 0; h < 24; h += 0.1) expect(on(h).length, `at ${h}`).toBeGreaterThan(0);
	for (const [i, h] of [5.75, 17.75].entries()) {
		expect(on(h)).toHaveLength(2);
		const [comes, goes] = [keepers[i], keepers[1 - i]];
		expect([on(h + 1), on(h - 1)]).toEqual([[comes], [goes]]);
		// Half an hour is thirty seconds, in which the one who comes gets there.
		const [from, to] = [post(comes, h - 0.5), post(comes, h)];
		const way = route(from, from.house, to);
		const long = way.reduce((n, p, k) => n + apart(k ? way[k - 1] : from, p), 0);
		expect(long / 1.9, comes.id).toBeLessThan(30);
	}
});

it('has one out of sight let the others go first for ten seconds, and no longer', () => {
	for (const afar of [true, false]) {
		const turns = new Turns();
		const walk = new Walk(later((function* () { yield; return [{ x: 9, z: 0 }]; })()));
		let [busy, waited] = [[] as Seek[], 0];
		for (; walk.seeks && waited < 20; waited += 1 / 30) {
			busy = Array.from({ length: SEEKS }, (_, k) => (busy[k] && !busy[k].done ? busy[k] : new Seek((function* () { for (let n = 0; n < 40; n++) yield; })())));
			for (const seek of busy) turns.asks(seek, true);
			walk.step({ x: 0, z: 0 }, 0, 1 / 30, turns, false, afar);
			turns.frame();
		}
		expect(waited, `afar: ${afar}`).toBeGreaterThan(afar ? 10 : 0);
		expect(waited, `afar: ${afar}`).toBeLessThan(afar ? 14 : 4);
	}
});
