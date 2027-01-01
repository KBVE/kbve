/** Two pages at one of the dead, each with modules of its own, and the zone between them. */
import { createWorld } from 'bitecs';
import { Vector3 } from 'three';
import { vi } from 'vitest';
import type { Game } from '../game';
import type { Item } from '../loot';
import type { Pack, Ref, Some } from '../pack';
import type { Made } from '../systems/foes';
import type { Deed, Own, Source } from '../tally';

type Counts = Record<string, number>;
/** What each of the dead has on them by their id, and the most the zone knows them to have, if it knows them. */
export const DEAD = { on: new Map<string, Some[]>(), most: new Map<string, Counts>() };

// These are the same for both pages, so none of them may hold what is one page's own.
vi.mock('../belongings', async (real) => {
	const all = await real<typeof import('../belongings')>();
	const { Pack } = await import('../pack');
	return {
		...all,
		belongings: (_: string, id: string) => {
			const pack = new Pack({ grids: { pack: { width: 10, height: 8, placed: [] } }, worn: { by_slot: {} } });
			for (const { ref, count, print, wear, sigil } of DEAD.on.get(id)!) pack.add(ref, count, print, wear, sigil);
			pack.news.length = 0;
			return pack;
		},
	};
});
vi.mock('../sources', async (real) => ({ ...(await real<object>()), foe: (_: number, id: string): Source | null => (DEAD.most.has(id) ? { kind: 'foe', id, most: DEAD.most.get(id)! } : null) }));
vi.mock('../risen', async (real) => ({ ...(await real<object>()), pall: () => {}, holds: () => 9 }));
vi.mock('../haul', () => ({ poseOf: () => null, Haul: class { done = false; rest(): void {} bend(): void { this.done = up.now; } } }));
vi.mock('../foe', async (real) => ({ ...(await real<object>()), Foe: class { constructor() { return stub(null); } } }));
vi.mock('../sever', async (real) => ({ ...(await real<object>()), Remains: class { lose(): void {} dispose(): void {} dress(): void {} show(): void {} } }));
vi.mock('../sword', async (real) => ({ ...(await real<object>()), swordPage: () => null }));
vi.mock('../psx', async (real) => ({ ...(await real<object>()), surface: () => null }));
vi.mock('../shadow', async (real) => ({ ...(await real<object>()), casts: <T>(mesh: T): T => mesh, ghost: () => null }));
/** Whether those who are hauled up stand by now. */
export const up = { now: false };
/** A body with no more of one than is asked for here. */
export function stub(fallen: object | null, spoils: { bow: object | null; arrows: number } = { bow: null, arrows: 0 }) {
	const foe = {
		kind: 'bandit', fallen, middle: new Vector3(), at: new Vector3(), figure: { rotation: { y: 0 }, parent: null }, limbs: [], print: null, gone: 0, cuts: 1, spoils, told: null,
		blood: { load: 9, become: () => {} }, level: { ground: () => 0 }, dispose: () => {}, update: () => {}, die: () => void (foe.fallen ??= {}), disarm: () => void (foe.spoils.bow = null), plunder: (n: number) => void (foe.spoils.arrows = n),
		clench: () => {}, without: () => {}, hold: () => {}, don: () => {}, strengthen: () => {},
	};
	return foe;
}

async function modules() {
	vi.resetModules();
	const [tally, foes, online, spoils, game, pack, strays, menu, zone, raise, loot, skill, save, leavings] = await Promise.all([import('../tally'), import('../systems/foes'), import('./foes'), import('../systems/spoils'), import('../game'), import('../pack'), import('../strays'), import('../menu'), import('../zone.fixture'), import('../spells/raise-dead'), import('../loot'), import('../skill'), import('../save'), import('../leavings')]);
	return { ...tally, ...foes, ...online, ...spoils, ...game, ...pack, ...strays, ...menu, ...zone, ...raise, ...loot, ...skill, ...leavings, SHARED: save.SHARED };
}
type Mods = Awaited<ReturnType<typeof modules>>;
let made: Promise<[Mods, Mods]> | null = null;
export const both = (): Promise<[Mods, Mods]> => (made ??= modules().then(async (a) => [a, await modules()]));

type Said = { search: [id: string, ref: string, count: number, had: number] } | { deed: Deed } | { raised: string };

/** What the zone has of the one dead, as sim/src/foe.rs, zone/src/sources.rs and zone/src/server.rs do it. */
export class World {
	readonly taken: Counts = {};
	readonly pages: Page[] = [];
	constructor(readonly id: string) {}

	get fate(): string {
		return `fate\t${this.id}\t1\t0\t\t${Object.entries(this.taken).map((t) => t.join(':')).join()}`;
	}
	/** They have been laid out anew, and are dead again. */
	relaid(): void {
		for (const ref of Object.keys(this.taken)) delete this.taken[ref];
		for (const page of this.pages) if (page.game.host) page.lines.push(`forgotten\t${this.id}`, this.fate);
	}
	private news(): void {
		for (const page of this.pages) if (page.game.host) page.lines.push(this.fate);
	}
	search(by: Page, [id, ref, count, had]: [string, string, number, number]): void {
		// Whose character the zone keeps takes from those it knows by a deed.
		if (by.account && DEAD.most.has(id)) return;
		if ((this.taken[ref] ?? 0) !== had) return void by.lines.push(`late\t${id}\t${ref}\t${count}`);
		this.taken[ref] = had + count;
		this.news();
	}
	/** Why what is moved off the dead is not there. */
	lacks({ kind, from, changes }: Deed): string | null {
		if (kind !== 'moved' || from?.kind !== 'foe') return null;
		const most = DEAD.most.get(from.id);
		return most && changes.every(([ref, n]) => (this.taken[ref] ?? 0) + n <= (most[ref] ?? 0)) ? null : 'spent';
	}
	moves({ kind, from, changes }: Deed): void {
		if (kind !== 'moved' || from?.kind !== 'foe') return;
		for (const [ref, n] of changes) this.taken[ref] = (this.taken[ref] ?? 0) + n;
		this.news();
	}
}

export interface Has {
	account: boolean;
	has: Some[];
	bow?: boolean;
	arrows?: number;
}

/** One player's page. What it tells and hears waits until it is had go. */
export class Page {
	readonly lines: string[] = [];
	readonly out: Said[] = [];
	readonly owns: Own[] = [];
	readonly account: boolean;
	readonly zone;
	pack: Pack;
	game!: Game;
	e = -1;
	private lay;
	private dead!: InstanceType<Mods['Dead']>;
	private foes!: InstanceType<Mods['Foes']>;

	constructor(readonly m: Mods, readonly world: World, readonly of: Has) {
		this.account = of.account;
		world.pages.push(this);
		this.pack = this.wide();
		const have: Counts = {};
		for (const some of of.has) {
			this.adds(this.pack, some);
			have[some.ref] = (have[some.ref] ?? 0) + some.count;
		}
		this.zone = new (class extends m.Held {
			override weighs(deed: Deed): string | null {
				const known = deed.seq <= (this.acks.get(deed.page) ?? 0);
				const why = known ? null : world.lacks(deed);
				if (why) this.acks.set(deed.page, deed.seq);
				const no = why ?? super.weighs(deed);
				if (!no && !known) world.moves(deed);
				return no;
			}
		})(have);
		this.begins();
		this.lay = this.laid();
		if (this.account) {
			m.tally.opens({ pack: this.pack, skills: new m.Skills() });
			this.zone.acks.set(m.PAGE, m.tally.told![1]);
			this.joins();
		}
	}

	private wide = () => new this.m.Pack({ grids: { pack: { width: 40, height: 40, placed: [] } }, worn: { by_slot: {} } });
	private adds = (to: Pack, { ref, count, print, wear, sigil }: Some) => to.add(ref, count, print, wear, sigil);

	private begins(): void {
		const { m, pack } = this;
		for (const of of [m.Carries, m.Enemy, m.Struck, m.Body, m.Side, m.In, m.Bulk]) of.length = 0;
		const ground = { ground: () => 0, collide: () => {}, struck: () => null };
		const drops = new m.Drops(ground as never);
		const lie = { drops, dropped: [], ground, gore: { forget: () => {} } };
		const clothe = () => ({ worn: [], covers: new Set() });
		this.game = {
			ecs: createWorld(), seed: m.SHARED, warren: { seed: m.SHARED }, pack, feet: new Vector3(), drops, lies: { dungeon: lie }, ground, claims: [], hauled: new Set(), rising: new Set(), lairs: new Map(), robbed: new Map(), host: null, hunts: { of: () => null }, figures: { clothe, copy: () => ({ getObjectByName: () => null, scale: { set: () => {} }, rotation: { y: 0 }, parent: null }), clip: () => null }, hands: { left: {}, right: {} }, kinds: { bandit: {} }, looks: { get: () => undefined }, blade: { material: { uniforms: { uTint: { value: { setHex: () => {} } } } } }, bearing: {}, realm: { in: false }, outside: false,
			life: { now: 90, dead: null, bolster: () => {} }, fed: new Map(), stains: { about: () => 9, pool: () => null }, skills: new m.Skills(), altar: { fought: 0 }, stage: { canvas: { width: 640, height: 480 }, camera: {}, world: { add: () => {} } }, menu: null,
		} as unknown as Game;
		const zone = { fights: () => this.lines.splice(0), search: (...search: [string, string, number, number]) => ({ search }) };
		this.foes = new m.Foes(this.game, {} as never, zone as never, (frame) => void this.out.push(frame as never), () => {});
		this.game.host = this.foes;
		this.dead = new m.Dead(this.game);
		Object.assign(m.tally, { pack: null });
		m.tally.tells = null;
		m.tally.strays = () => m.strays(this.game, [...m.Carries, ...(this.game.hauled ?? [])]);
		m.tally.relays = (all) => all.forEach(({ pile, some: { ref, count, print, wear, sigil } }) => drops.lay(ref, { x: 0, z: 0 }, print, wear, sigil, undefined, count, pile));
	}
	private joins(): void {
		const { tally } = this.m;
		this.out.push(...tally.owes().map((deed) => ({ deed })));
		tally.tells = (deed) => void this.out.push({ deed });
		for (const own of this.zone.meets()) tally.hears(own);
	}

	/** The line goes, and nothing more comes by it. */
	parts(): void {
		this.foes.clear();
		this.game.host = null;
		this.m.tally.tells = null;
		this.out.length = this.owns.length = this.lines.length = 0;
	}
	/** The line is there again, and tells all there is. */
	comes(fate = this.world.fate): void {
		this.game.host = this.foes;
		this.lines.push('anew', fate);
		if (this.account) this.joins();
		this.foes.hears();
	}

	private laid() {
		const lay = stub({}, { bow: this.of.bow ? {} : null, arrows: this.of.arrows ?? 0 });
		this.e = this.m.enlist(this.game, { who: { id: this.world.id }, foe: lay, body: { dress: () => {}, dispose: () => {}, seams: {} } } as unknown as Made, 'foe');
		return lay;
	}
	/** Is told of them on a page that was loaded, and has their body as it was laid out `anew`: one that died before the load is not there. */
	finds(anew: boolean): void {
		if (this.there) this.leaves();
		if (anew) this.lay = this.laid();
		this.lines.push('anew', this.world.fate);
		this.foes.hears();
	}
	/** Another of the dead, of whom nobody else knows. */
	lays(id: string): number {
		return this.m.enlist(this.game, { who: { id }, foe: stub({}), body: { dress: () => {}, dispose: () => {}, seams: {} } } as unknown as Made, 'foe');
	}
	/** Whether they lie there still: another may have their number since. */
	get there(): boolean {
		return this.m.Enemy[this.e] === (this.lay as unknown);
	}
	/** What the dead one has on this page. */
	get body(): Pack | null {
		return this.there ? (this.m.Carries[this.e] ?? null) : null;
	}
	get lies(): Item[] {
		return this.game.drops.items;
	}
	/** Searches them, and does something there as a click does. */
	private at(does: (theirs: Pack) => void, e = this.e): void {
		const { m, game } = this;
		m.search(game, { e, foe: m.Enemy[e] } as never);
		const { with: other } = game.menu!;
		const [{ from, pack }, act] = [other!, () => does(other!.pack)];
		pack.pile ??= m.tally.calls();
		if (from) m.takes(from, act, '', pack.pile);
		else m.lays(act, pack.pile);
		other!.after!();
		m.toggle(game);
	}
	hands(from: Pack, to: Pack, some: Some): void {
		const like = ({ item }: Pack['grid']['placed'][number]) => key({ ref: item.item_ref as Ref, count: 1, ...this.m.own(item) }) === key(some);
		let left = some.count;
		for (const laid of from.grid.placed.filter(like)) {
			const n = Math.min(left, laid.item.count);
			if (!n) continue;
			this.adds(to, { ...some, count: n });
			if (!(laid.item.count -= n)) from.scrap(laid);
			left -= n;
		}
	}
	puts = (some: Some, e = this.e): void => this.at((theirs) => this.hands(this.pack, theirs, some), e);
	gets = (some: Some, e = this.e): void => this.at((theirs) => this.hands(theirs, this.pack, some), e);
	all(): void {
		const { m, game, e } = this;
		m.search(game, { e, foe: m.Enemy[e] } as never);
		m.takeAll(game);
		m.toggle(game);
	}
	looks = (): void => this.at(() => {});
	on = (pack: Pack): Some[] => pack.grid.placed.map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...this.m.own(item) }));

	raises(): void {
		const { m, game, e } = this;
		this.dead.raise(m.Enemy[e], 1);
		this.out.push({ raised: this.world.id });
		m.clears(game);
	}
	/** Gets those who were raised on their feet, or has them fall and be gone. */
	stands(ends = false): void {
		up.now = true;
		this.dead.update(0.1);
		up.now = false;
		for (const h of ends ? [...this.dead.all] : []) {
			h.foe.fallen = {} as never;
			h.lies = 9;
			this.dead.update(0.1);
		}
	}
	/** One of the dead who raises others gets the body up. */
	roused(): void {
		const { m, game, e } = this;
		const pack = m.Carries[e];
		game.claims.push(e);
		m.clears(game);
		if (!pack) return;
		const by = m.enlist(game, { who: { id: 'roused' }, foe: stub({}), body: { dress: () => {}, dispose: () => {} } } as unknown as Made, 'foe');
		m.Carries[by] = pack;
	}
	/** The player goes far off. */
	leaves(): void {
		if (this.there) this.m.remove(this.game, this.e);
	}
	/** Lays one down that is the player's own. */
	lets(some: Some): void {
		const { m } = this;
		const pile = m.tally.calls();
		m.lays(() => m.loses(this.pack, some.ref, some.count, some), pile);
		this.game.drops.lay(some.ref, { x: 0, z: 0 }, some.print, some.wear, some.sigil, undefined, some.count, pile);
	}
	picks(item: Item): void {
		const { ref, count, print, wear, sigil, from, pile } = item;
		this.m.takes(from ? { ...from, most: DEAD.most.get(from.id)! } : null, () => this.pack.add(ref, count, print, wear, sigil), '', pile);
		this.game.drops.take(item);
	}

	/** The zone hears so much of what was told. */
	tells(most = Infinity): void {
		this.m.tally.hurries();
		for (const one of this.out.splice(0, most)) {
			if ('search' in one) this.world.search(this, one.search);
			else if ('deed' in one) this.owns.push(...this.zone.answers([one.deed]));
			else for (const page of this.world.pages) if (page !== this) page.lines.push('raised');
		}
	}
	/** The page hears all that the zone has said. */
	hears(): void {
		for (const own of this.owns.splice(0)) this.m.tally.hears(own);
		const raised = this.lines.includes('raised');
		this.lines.splice(0, Infinity, ...this.lines.filter((line) => line !== 'raised'));
		this.foes.hears();
		if (!raised || !this.there) return;
		this.m.yields(this.game, this.e);
		this.game.claims.push(this.e);
		this.m.clears(this.game);
	}
	/** Another page, by a save. */
	loads(): void {
		const { m, game } = this;
		const page = String(1 + Math.floor(Math.random() * 1e9));
		const as = <T>(of: T): T => JSON.parse(JSON.stringify(of).replaceAll(String(m.PAGE), page));
		m.tally.tidies();
		const lies = [...this.lies.map(({ ref, count, print, wear, sigil, from, pile }) => ({ ref, count, print, wear, sigil, from, pile })), ...(this.there ? m.quivered(game, this.e) : [])].map((one) => ({ ...one, at: { x: 0, z: 0 } }));
		const [owes, was, drops, drawn] = [as(m.tally.owes()), as(this.pack.kept), as(lies) as (Some & Pick<Item, 'from' | 'pile'>)[], as(m.tally.drawn)];
		for (const map of [this.zone.acks, (this.zone as unknown as { kept: Map<number, number> }).kept]) {
			const all = [...map];
			map.clear();
			for (const [of, n] of all) map.set(of === m.PAGE ? Number(page) : of, n);
		}
		this.zone.piles = new Map(as([...this.zone.piles]));
		this.out.length = this.owns.length = this.lines.length = 0;
		const { kept, over } = m.mend(was, {}, this.zone.sheet, owes, [], {}, () => m.listed(drops as never));
		this.pack = new m.Pack(kept);
		this.pack.thrown.push(...over);
		this.begins();
		for (const { ref, count, print, wear, sigil, from, pile } of drops) this.game.drops.lay(ref, { x: 0, z: 0 }, print, wear, sigil, from, count, pile);
		m.tally.opens({ pack: this.pack, skills: new m.Skills() }, owes, drawn);
		this.joins();
	}
	saves(): void {
		this.m.tally.tidies();
	}

	/** All the player has or could have again: with them, lying about, or put on a body. */
	get mine(): Record<string, number> {
		const { m, game } = this;
		const packs = new Set([...m.Carries, ...(game.hauled ?? [])].filter((of) => of && of !== this.body));
		return sum(this.on(this.pack), this.pack.thrown, this.lies.map((item) => ({ ref: item.ref, count: item.count, ...m.own(item) })), ...[...packs].map(this.on), this.body ? m.put(this.body) : []);
	}
}

export const key = ({ ref, print, wear, sigil }: Some): string => [ref, print ?? '', wear || '', sigil ?? ''].join(' ').trim();
export function sum(...all: Some[][]): Record<string, number> {
	const by: Record<string, number> = {};
	for (const some of all.flat()) by[key(some)] = (by[key(some)] ?? 0) + some.count;
	return Object.fromEntries(Object.entries(by).filter(([, n]) => n).sort());
}
