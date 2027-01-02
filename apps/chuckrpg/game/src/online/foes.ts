import { Vector3, type Scene } from 'three';
import { query } from 'bitecs';
import { Body, Carries, Enemy, Folk, Hunts, In, Side, Struck, here, those, type Game } from '../game';
import type { Foe } from '../foe';
import { COMES, GOES, LEAVES, SIGHT, type Dweller } from '../haunts';
import { NAMES, WHOLE } from '../limbs';
import { ARROW, BOW, own, type Pack, type Some } from '../pack';
import { put, scraps, strip, theirs } from '../leavings';
import type { Item } from '../loot';
import { draws } from '../piles';
import { has, lost } from '../sever';
import { COMES as DRAWN } from '../swing';
import { NOCKED } from '../foe';
import { raid, raids } from '../raid';
import { rival } from '../rival';
import { arm, clothe, dwells, home, remove, send, shuts } from '../systems/foes';
import { SHARED } from '../save';
import { foe as source } from '../sources';
import { COLD } from '../sorcery';
import { strays } from '../strays';
import { bare, carried } from '../systems/spoils';
import { loses, tally } from '../tally';
import { words } from '../words';
import { Fellow } from './fellow';
import { LORD, Lord, hallOf } from './lord';
import { Frights, KIND } from './frights';
import { Track, type Seen } from './track';
import { Turn } from './turn';
import type { Zone } from './zone';

type Place = ReturnType<typeof here>;

/** How many numbers `ZoneClient.foes` has for each. */
const FIELDS = 12;
/** How many one page may move, the nearest first. */
const LEADS = 16;
/** From how near this page takes a raider on, and how far off it lets one go, which the zone then walks, in metres: it knows no ways further off than `Ways` does. */
export const TAKES = [13, 16] as const;
/** Who struck a blow that another page tells of: nobody there is here, so that it is not laid to this player. */
const ELSEWHERE = -1;
/** How many times a second they are told of. */
const TELLS = 15;
/** How long one may stand here that the zone has elsewhere, or that fell here and not there, in seconds. */
const STRAYS = 1.5;
/** How near a torch lies that they are seen to pick up, how far ahead one they let go of comes down, in metres, and how fast it goes, in metres a second. */
const REACH = 2.5;
const THROWS = 6;
const THROWN = 9;
/** One put off for so long is frozen, in seconds. */
const FROZEN = COLD.holds * 0.9;
/** How the zone names a wolf. */
const WOLF = /^wolf (\d+)$/;
/** How hard what was cut off flies, in metres a second. */
const FLIES = 1.8;

/** What the zone has of one: what it has lost, what is left of each limb, and what was taken from it. */
export interface Fate {
	dead: boolean;
	gone: number;
	health: number[];
	taken: Map<string, number>;
}

export type Told = { what: 'anew' } | { what: 'blow'; foe: string; way: Vector3; dazes: number } | { what: 'fate'; foe: string; fate: Fate } | { what: 'forgotten'; foe: string } | { what: 'late'; foe: string; ref: string; count: number };

/** One line of `ZoneClient.fights`. */
export function news(line: string): Told {
	const [what, foe, ...rest] = line.split('\t');
	const all = (of: string) => (of ? of.split(',') : []);
	switch (what) {
		case 'blow':
			return { what, foe, way: new Vector3(Number(rest[1]), 0, Number(rest[2])), dazes: Number(rest[3]) };
		case 'fate': {
			const taken = all(rest[3]).map((t): [string, number] => [t.slice(0, t.lastIndexOf(':')), Number(t.slice(t.lastIndexOf(':') + 1))]);
			return { what, foe, fate: { dead: rest[0] === '1', gone: Number(rest[1]), health: rest[2] ? all(rest[2]).map(Number) : [...WHOLE], taken: new Map(taken) } };
		}
		case 'late':
			return { what, foe, ref: rest[0], count: Number(rest[1]) };
		case 'forgotten':
			return { what, foe };
		default:
			return { what: 'anew' };
	}
}

/** One who stands or lies here as the zone has it. */
interface Known {
	turn: Turn;
	/** The body that follows its track, while another moves it. */
	of: Fellow | null;
	/** Its blows and shots as others count them, and as the body here had them. */
	blows: number;
	shots: number;
	struck: number;
	loosed: number;
	/** For how long the zone and this page have not agreed on whether it is here, in seconds. */
	strays: number;
}

/** What `ZoneClient.lead` is told of one: how far a shot is, as `Seen.drawn` has it. */
export const drawn = (t: number | null): number => (t === null || t >= DRAWN ? 0 : t < NOCKED ? t / NOCKED / 2 : 0.5 + (t - NOCKED) / (DRAWN - NOCKED) / 2);

/** Has one lose here what it has lost elsewhere. */
export function maim(game: Game, e: number, gone: number): void {
	const hit = Struck[e];
	const { seams } = Body[e];
	const { y } = hit.figure.rotation;
	const fly = new Vector3(-Math.sin(y), 1, -Math.cos(y)).multiplyScalar(FLIES);
	for (let missing = gone & ~hit.gone; missing; missing = gone & ~hit.gone) {
		const cuts = seams.cuts.map((_, n) => n).filter((n) => has(missing, n) && (seams.beyond[n] & ~gone) === 0);
		if (!cuts.length) break;
		// The one nearest the trunk has all the rest come off with it.
		const size = (n: number) => seams.cuts.filter((_, k) => has(seams.beyond[n], k)).length;
		game.gore.sever(hit, Body[e], cuts.reduce((a, b) => (size(b) > size(a) ? b : a)), fly.clone());
	}
}

/** The foes of the dungeon, the same for all who are near them. The page of the nearest player has each fight, and all pages tell the zone of their blows. */
export class Foes {
	private readonly fates = new Map<string, Fate>();
	private readonly tracks = new Map<string, { track: Track; seen: Seen; torch: boolean; kind: string; by: 'own' | 'other' | null }>();
	private readonly here = new Map<number, Known>();
	/** What was taken from each, as far as what lies on it here goes. */
	private readonly had = new Map<string, Map<string, number>>();
	/** What the zone had told was taken from each as the line went. */
	private readonly was = new Map<string, Map<string, number>>();
	/** What the one that is being searched had of their own when last looked at. */
	private open: { id: string; pack: Pack; left: Some[] } | null = null;
	/** What the player had of each, off which pack that came, and what of it fell. */
	private readonly got = new Map<string, { some: Some[]; pack: Pack | null; fell: Item[] }>();
	private now = 0;
	private real = 0;
	private owed = 0;
	private led = false;
	/** Whether the zone has told of its foes on this line, and its raiders that stayed when an earlier one fell. */
	private answered = false;
	private readonly stayed = new Set<string>();
	/** The last raid the player was told of. */
	private warned = '';
	/** What each wolf of the valley has lost, by its number. */
	readonly maimed = new Map<number, number>();
	/** Those of the village who are in danger. */
	readonly frights: Frights;
	/** The beast of the great hall. */
	readonly lord: Lord;

	constructor(
		private readonly game: Game,
		private readonly scenes: Record<Place, Pick<Scene, 'add' | 'children'>>,
		private readonly zone: Pick<Zone, 'lead' | 'foe_names' | 'foes' | 'blow' | 'search' | 'fights'>,
		private readonly send: (frame: Uint8Array) => void,
		private readonly flies: (from: Vector3, to: Vector3, pull: number) => void,
	) {
		this.frights = new Frights(game, scenes.valley);
		this.lord = new Lord(game, (id, harm, gone, way, dazes) => this.blow(id, 0, harm, gone, way.x, way.z, dazes));
	}

	/** Tells of a blow that landed here. */
	private blow(...of: Parameters<Zone['blow']>): void {
		this.game.altar.fought = 0;
		this.send(this.zone.blow(...of));
	}

	/** Those the zone knows of, wherever they are: nobody waits for them where they were laid out. */
	get known(): ReadonlyMap<string, unknown> {
		return this.fates;
	}

	/** Takes in a snapshot. `me` is this player's number. */
	hear(tick: number, me: number): void {
		const all = this.zone.foes();
		const below = here(this.game) === 'dungeon';
		const there = new Set<string>();
		const folk: Parameters<Frights['hear']>[1][number][] = [];
		const lords: Parameters<Lord['hear']>[1][number][] = [];
		this.zone.foe_names().forEach((line, i) => {
			const [id, kind, by] = line.split('\t');
			const [x, y, z, yaw, pitch, blows, step, guarding, shots, drawn, torch, under] = Array.from({ length: FIELDS }, (_, k) => all[i * FIELDS + k]);
			if (!!under !== below) return;
			const seen: Seen = { x, y, z, yaw, pitch, air: false, riding: false, blows, step, guarding: false, sheathed: !guarding, shots, drawn, act: 0, acts: 0, hurts: 0, dead: false, below, string: 0, tugs: false, spell: 0, minion: false, whole: true };
			const whose = Number(by) === me ? 'own' : Number(by) ? 'other' : null;
			if (kind === KIND) return void folk.push({ id, seen, by: whose });
			if (kind === LORD) return void lords.push({ id, seen, by: whose });
			const track = this.tracks.get(id)?.track ?? new Track();
			track.hear(tick, seen);
			this.tracks.set(id, { track, seen, torch: !!torch, kind, by: whose });
			there.add(id);
			if (!raids(id) || raid(id) === this.warned) return;
			this.warned = raid(id);
			this.game.pack.news.push(words('news.raid'));
		});
		this.frights.hear(tick, folk);
		this.lord.hear(tick, lords);
		for (const id of this.tracks.keys()) if (!there.has(id)) this.tracks.delete(id);
	}

	/** Takes in what became of them, and the blows of others. */
	hears(): void {
		const all = this.zone.fights().map(news);
		this.answered = true;
		// The zone knows nothing of a dungeon that is the player's own.
		const shared = this.game.seed === SHARED;
		if (all.some((n) => n.what === 'anew')) {
			this.parts();
			this.fates.clear();
			this.maimed.clear();
			this.lord.anew();
			this.tracks.clear();
			for (const e of this.searched().values()) if (this.open?.pack !== Carries[e]) shuts(this.game, e);
			if (shared) this.game.haunts?.forget();
			for (const e of this.here.keys()) this.lose(e);
		}
		for (const n of all) {
			const wolf = 'foe' in n ? WOLF.exec(n.foe) : null;
			const hall = 'foe' in n ? hallOf(n.foe) : null;
			if (hall !== null) {
				if (n.what === 'fate') this.lord.fated(hall, n.fate);
				else if (n.what === 'forgotten') this.lord.forgotten(hall);
				else if (n.what === 'blow') this.lord.struck(hall, n.way, n.dazes);
			} else if (wolf) {
				if (n.what === 'fate') this.maimed.set(Number(wolf[1]), n.fate.gone);
				else if (n.what === 'forgotten') this.maimed.delete(Number(wolf[1]));
			} else if ('foe' in n && !shared && !raids(n.foe)) continue;
			else if (n.what === 'blow') this.struck(n.foe, n.way, n.dazes);
			else if (n.what === 'forgotten') {
				this.fates.delete(n.foe);
				this.had.delete(n.foe);
				this.got.delete(n.foe);
				tally.renews('foe', n.foe);
				this.game.haunts?.rise(n.foe);
				const e = raids(n.foe) ? this.find(n.foe) : undefined;
				if (e !== undefined) this.drops(e);
			} else if (n.what === 'fate') {
				this.fates.set(n.foe, n.fate);
				if (n.fate.dead) this.game.haunts?.fall(n.foe);
				// A heap that has got up lies nowhere any more.
				if (/,[hg]\d+$/.test(n.foe) && !this.game.rising.has(n.foe)) this.game.chambers.stir(n.foe);
				this.fated(n.foe);
			} else if (n.what === 'late') this.late(n.foe, n.ref, n.count);
		}
		if (all.some((n) => n.what === 'anew')) tally.gone = (id) => (shared ? this.fates.get(id)?.taken : undefined);
		if (shared && all.some((n) => n.what === 'anew')) tally.anew(new Set(this.fates.keys()));
		if (!all.some((n) => n.what === 'anew')) return;
		for (const e of this.all())
			if (!this.agrees(e) || (raids(home(e)) && !this.fates.has(home(e)))) {
				for (const of of [this.had, this.got]) of.delete(home(e));
				this.drops(e);
			}
		const lie = this.searched();
		for (const id of [...this.had.keys()]) {
			const e = lie.get(id);
			if (e !== undefined && In[e] !== here(this.game)) continue;
			const told = this.repeats(id);
			this.was.delete(id);
			if (told || e !== undefined) continue;
			this.had.delete(id);
			this.got.delete(id);
		}
	}

	/** The dead who lie here and were looked at, by their id. */
	private searched(): Map<string, number> {
		return new Map([...those(this.game, 'dungeon'), ...those(this.game, 'valley')].filter((e) => Side[e] === 'foe' && Enemy[e].fallen && Carries[e]).map((e) => [home(e), e]));
	}

	/** Tells again of what the player took that the zone had not heard of as the line went, or has it go back where others were before them since. Returns whether there was any. */
	private repeats(id: string): boolean {
		const [had, fate, was] = [this.had.get(id), this.fates.get(id), this.was.get(id)];
		// Whose character the zone keeps has a deed tell of what is off those it knows.
		if (!had || !fate || (tally.tells && source(this.game.seed, id))) return false;
		let told = false;
		for (const [ref, count] of [...had]) {
			const [before, taken] = [was?.get(ref) ?? 0, fate.taken.get(ref) ?? 0];
			const mine = this.got.get(id)?.some.reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0) ?? 0;
			const n = Math.min(count - before, mine);
			if (taken < before) had.set(ref, taken);
			else if (n > 0 && taken - before < n) {
				told = true;
				if (taken === before) this.send(this.zone.search(id, ref, n, taken));
				else this.late(id, ref, n);
			}
		}
		return told;
	}

	/** Keeps what the zone had told of those who were searched, for when the line is there again. */
	private parts(): void {
		for (const id of this.had.keys()) if (this.fates.has(id)) this.was.set(id, this.fates.get(id)!.taken);
	}

	/** Has one here no more. */
	private drops(e: number): void {
		this.lose(e);
		this.here.delete(e);
		remove(this.game, e);
	}

	private all(): number[] {
		return those(this.game, here(this.game)).filter((e) => Side[e] === 'foe');
	}

	private find(id: string): number | undefined {
		return [...those(this.game, 'dungeon'), ...those(this.game, 'valley')].find((e) => Side[e] === 'foe' && home(e) === id);
	}

	/** Whether one is as hurt here as the zone has it. */
	private agrees(e: number): boolean {
		const foe = Enemy[e];
		const fate = this.fates.get(home(e)) ?? { dead: false, gone: 0, health: WHOLE };
		return fate.dead === !!foe.fallen && fate.gone === foe.gone && (fate.dead || foe.limbs.every((l) => Math.abs(l.health - fate.health[NAMES.indexOf(l.name)]) < 0.05));
	}

	/** Has one lose nothing that is told of while `what` is done. */
	private quietly(foe: Foe, what: () => void): void {
		const { told } = foe;
		foe.told = null;
		what();
		foe.told = told;
	}

	/** Shows another player's blow. */
	private struck(id: string, way: Vector3, dazes: number): void {
		const e = this.find(id);
		if (e === undefined) return;
		const foe = Enemy[e];
		this.quietly(foe, () => {
			if (way.lengthSq() > 1e-6) foe.hit(way, way.length(), undefined, ELSEWHERE);
			if (dazes >= FROZEN) foe.freeze(dazes);
			else if (dazes) foe.reel(dazes);
		});
		if (dazes && this.here.get(e)?.turn.mine) this.game.fray?.turn(e, dazes);
	}

	/** Has the body here as hurt as the zone has it. */
	private fated(id: string): void {
		const [e, fate] = [this.find(id), this.fates.get(id)];
		if (e === undefined || !fate) return;
		const { game } = this;
		const foe = Enemy[e];
		this.quietly(foe, () => {
			const back = new Vector3(-Math.sin(foe.figure.rotation.y), 0, -Math.cos(foe.figure.rotation.y));
			maim(game, e, fate.gone);
			// Blows add up, so the least there was is what there is, but for one who mends.
			for (const l of foe.limbs) l.health = rival(id) ? (fate.health[NAMES.indexOf(l.name)] ?? l.health) : Math.min(l.health, fate.health[NAMES.indexOf(l.name)] ?? l.health);
			if (fate.dead) foe.die(back);
		});
		if (foe.fallen) this.lose(e);
		if (Carries[e]) this.strips(id, Carries[e], e);
		// Nobody looked here yet, but the bow and arrows show.
		else if (foe.fallen && game.host && [BOW, ARROW].some((ref) => fate.taken.has(ref))) carried(game, e);
	}

	/** Takes from what lies on one what others have had of it. */
	strips(id: string, pack: Pack, e?: number): void {
		const had = this.had.get(id) ?? new Map<string, number>();
		this.had.set(id, had);
		let took = false;
		for (const [ref, count] of this.fates.get(id)?.taken ?? []) {
			took = strip(pack, ref, Math.max(0, count - (had.get(ref) ?? 0))) > 0 || took;
			had.set(ref, Math.max(count, had.get(ref) ?? 0));
		}
		if (!took) return;
		if (e !== undefined) bare(this.game, e);
		this.looks(pack);
	}

	private looks(pack: Pack): void {
		if (this.open?.pack === pack) this.open.left = theirs(pack);
	}

	/** Tells of what a wolf has lost here. */
	severs(wolf: number, gone: number): void {
		this.maimed.set(wolf, gone);
		this.send(this.zone.blow(`wolf ${wolf}`, 0, 0, gone, 0, 0, 0));
	}

	/** One is searched. */
	opens(e: number, pack: Pack): void {
		this.open = { id: home(e), pack, left: theirs(pack) };
	}

	/** Tells of what the player has taken of the dead one's own since last looked at. */
	took(): void {
		if (!this.open) return;
		const { id, left, pack } = this.open;
		const now = theirs(pack);
		this.open.left = now.map((some) => ({ ...some }));
		this.gets(id, left.map((some) => ({ ...some, count: some.count - draws(now, some, some.count, true) })).filter(({ count }) => count)).pack = pack;
	}

	/** Some of what one of the dead had falls where the player is: `own` is what nobody was told of yet. */
	spills(id: string, fell: readonly Item[], own: readonly Some[] = []): void {
		this.gets(id, own).fell.push(...fell);
		if (this.open?.id === id) this.open = null;
	}

	private gets(id: string, some: readonly Some[]) {
		const got = this.got.get(id) ?? { some: [], pack: null, fell: [] };
		this.got.set(id, got);
		const had = this.had.get(id) ?? new Map<string, number>();
		this.had.set(id, had);
		got.some.push(...some);
		for (const ref of new Set(some.map((s) => s.ref))) {
			const [before, count] = [had.get(ref) ?? 0, some.reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0)];
			this.send(this.zone.search(id, ref, count, before));
			had.set(ref, before + count);
		}
		return got;
	}

	/** Takes back up to all of what the player had of one: what fell and lies there first, then what whoever got up has on, and else what is just like it. */
	private loses(id: string, got: { some: Some[]; pack: Pack | null; fell: Item[] }, one: Some, on: Pack | undefined): number {
		const { game } = this;
		let left = one.count;
		const lies = Object.values(game.lies).map(({ drops }) => drops);
		// What whoever got up had on falls anew as they do, and is told apart by whom it is from.
		for (const item of new Set([...got.fell, ...lies.flatMap(({ items }) => items.filter(({ from }) => from?.kind === 'foe' && from.id === id))]))
			if (left >= item.count && draws([{ ref: item.ref, count: 1, ...own(item) }], one, 1, true) && lies.some((drops) => drops.take(item))) left -= item.count;
		const off = (pack: Pack, count: number) => {
			const n = scraps(pack, { ...one, count });
			left -= n;
			const e = Carries.indexOf(pack);
			// A wolf has a body and nothing on it that shows.
			if (n && Body[e] && Enemy[e]) clothe(game, Body[e], Enemy[e], pack);
		};
		if (left && got.pack && got.pack !== on && (game.hauled.has(got.pack) || Carries.includes(got.pack))) off(got.pack, left);
		left -= loses(game.pack, one.ref, left, one).reduce((n, { count }) => n + count, 0);
		// The player may have put it back, or on another, or laid it down since.
		for (const pack of new Set([on, ...Carries, ...game.hauled])) if (pack && left) off(pack, draws(put(pack), one, left, true));
		for (const stray of left ? strays(game, []) : []) {
			const n = stray.from ? 0 : draws([{ ...stray.some }], one, left, true);
			if (n) stray.be(n < stray.some.count ? { ...stray.some, count: stray.some.count - n } : null);
			left -= n;
		}
		return one.count - left;
	}

	/** Someone else was before the player: what they took goes back, and nothing of the player's own. */
	private late(id: string, ref: string, count: number): void {
		const { pack } = this.game;
		const had = this.had.get(id);
		const before = Math.max(0, (had?.get(ref) ?? 0) - count);
		had?.set(ref, before);
		const e = this.find(id);
		const on = e === undefined ? undefined : Carries[e];
		const got = this.got.get(id);
		const [back, again]: Some[][] = [[], []];
		// Off one who has got up nothing can be taken anew, so what nobody else had stays with the player.
		const theirs = (this.fates.get(id)?.taken.get(ref) ?? 0) - before;
		const keeps = on || theirs <= 0 ? 0 : Math.max(0, count - theirs);
		let left = count;
		for (const some of got?.some.filter((s) => s.ref === ref).reverse() ?? []) {
			const n = Math.min(left, some.count);
			back.push({ ...some, count: this.loses(id, got!, { ...some, count: Math.min(n, Math.max(0, left - keeps)) }, on) });
			[some.count, left] = [some.count - n, left - n];
			if (left < keeps) again.push({ ...some, count: Math.min(n, keeps - left) });
		}
		if (got) got.some = got.some.filter((s) => s.count);
		if (again.length) {
			had?.set(ref, before + theirs);
			this.gets(id, again);
		}
		pack.news.push(words('news.late'));
		if (e === undefined || !on) return;
		for (const some of back) {
			const n = some.count - on.add(some.ref, some.count, some.print, some.wear, some.sigil);
			if (n) on.theirs?.push({ ...some, count: n });
		}
		on.news.length = 0;
		this.looks(on);
		this.strips(id, on, e);
	}

	/** Whether another page moves one, so that it neither thinks nor strikes here. */
	follows(e: number): boolean {
		return !!this.here.get(e)?.of;
	}

	/** Moves one as whoever has it tells. Returns whether anyone else does. */
	moves(e: number): boolean {
		const known = this.here.get(e);
		const at = this.tracks.get(home(e));
		if (!known?.of || !at) return false;
		this.torch(e, at.torch);
		known.of.update(this.real, at.track.at(this.now), [this.game.stage.camera.position, ...this.game.eyes]);
		return true;
	}

	/** Has a torch in its hand, or out of it, as whoever moves it does. */
	private torch(e: number, burns: boolean): void {
		const foe = Enemy[e];
		if (burns === (foe.torch || !!foe.brand)) return;
		const { brands } = this.game.lies[In[e]];
		if (burns) {
			const far = ({ body }: { body: { points: { at: Vector3 }[] } | null }) => body!.points[0].at.distanceTo(foe.at);
			const [lies] = brands.lying().filter((b) => !b.of && far(b) < REACH).sort((a, b) => far(a) - far(b));
			return brands.give(lies ?? brands.toss(foe.middle, new Vector3(0, 1, 0), new Vector3()), foe);
		}
		const { y } = foe.figure.rotation;
		brands.hurl(foe, new Vector3(Math.sin(y), 0, Math.cos(y)).multiplyScalar(THROWS).add(foe.at), e, THROWN);
	}

	/** One frame: `now` is the moment of the zone that is shown, and `others` where the other players are. */
	run(dt: number, now: number, others: readonly { x: number; z: number }[]): void {
		const { feet, life, realm } = this.game;
		[this.now, this.real] = [now, dt];
		// Whoever is dead, or looks at something else, lets others have them.
		const away = realm.in || life.dead !== null || !!this.game.menu || !!this.game.map || !!this.game.book;
		const all = this.all();
		for (const e of this.here.keys()) if (!all.includes(e)) this.here.delete(e);
		const far = (at: { x: number; z: number }, to: { x: number; z: number }) => Math.hypot(at.x - to.x, at.z - to.z);
		for (const e of all) {
			const [foe, id] = [Enemy[e], home(e)];
			foe.told ??= (limb, harm, gone, way, dazes) => this.blow(id, NAMES.indexOf(limb), harm, gone, way.x, way.z, dazes);
			const known = this.here.get(e) ?? { turn: new Turn(), of: null, blows: 0, shots: 0, struck: foe.struck, loosed: foe.shots, strays: 0 };
			this.here.set(e, known);
			const at = this.tracks.get(id);
			const strays = foe.fallen ? !!at && !this.fates.get(id)?.dead : !at && this.fates.has(id);
			known.strays = strays ? known.strays + dt : 0;
			// In the dungeon those left behind are seen to where they are laid out.
			const left = (known.of || (raids(id) && foe.fallen)) && In[e] === 'valley' && far(feet, foe.at) > (raids(id) ? LEAVES : GOES);
			if (left || known.strays > STRAYS) {
				this.drops(e);
				continue;
			}
			if (foe.fallen) {
				this.lose(e);
				continue;
			}
			const nearest = Math.min(Infinity, ...others.map((o) => far(o, foe.at)));
			const off = far(feet, foe.at);
			// The zone walks a raider nobody is by.
			const walks = raids(id) && !!at && off > TAKES[Number(known.turn.mine)];
			const mine = walks ? known.turn.leave() : known.turn.take(dt, at?.by ?? null, away ? Infinity : off, nearest);
			if (mine && known.of) {
				Object.assign(known, { blows: at?.seen.blows ?? 0, shots: at?.seen.shots ?? 0, struck: foe.struck, loosed: foe.shots });
				this.lose(e);
			} else if (!mine && !known.of && at) known.of = new Fellow(this.game, this.scenes[In[e]], id, '', at.seen, { kind: foe.kind, gone: foe.gone, worn: [], held: '' }, this.flies, false, { who: { id, kind: foe.kind, at: foe.at, yaw: 0, gone: 0 }, foe, body: Body[e], outline: null! });
		}
		const folk = Array.from(query(this.game.ecs, [Folk]));
		this.frights.run(dt, now, folk, (at) => [away ? Infinity : far(feet, at), Math.min(Infinity, ...others.map((o) => far(o, at)))]);
		this.lord.run(dt, now, others, (at) => [away ? Infinity : far(feet, at), Math.min(Infinity, ...others.map((o) => far(o, at)))]);
		if (!realm.in) this.gather(far);
		this.owed += dt;
		if (this.owed < 1 / TELLS) return;
		this.owed = 0;
		this.lead(realm.in ? [] : this.all().filter((e) => !Enemy[e].fallen && this.here.get(e)?.turn.mine).sort((a, b) => far(feet, Enemy[a].at) - far(feet, Enemy[b].at)).slice(0, LEADS - 1), realm.in ? [] : here(this.game) === 'valley' ? this.frights.told(folk) : this.lord.told());
	}

	/** Gives a body to one others have brought near, one a frame. */
	private gather(far: (a: { x: number; z: number }, b: { x: number; z: number }) => number): void {
		const { feet, kinds, rising } = this.game;
		const about = new Set([...those(this.game, 'dungeon'), ...those(this.game, 'valley')].map(home));
		const [next] = [...this.tracks].filter(([id, { seen, kind }]) => !about.has(id) && !rising.has(id) && !this.fates.get(id)?.dead && kind in kinds && far(seen, feet) < (raids(id) && here(this.game) === 'valley' ? SIGHT : COMES));
		if (!next) return;
		const [id, { kind, seen }] = next;
		const fate = this.fates.get(id);
		const who: Dweller = { id, kind: kind as Dweller['kind'], at: { x: seen.x, z: seen.z }, yaw: seen.yaw, gone: fate?.gone ?? 0, ...(fate && { health: Object.fromEntries(fate.health.map((h, i) => [NAMES[i], h])) }) };
		const e = dwells(this.game, who);
		const place = here(this.game);
		if (place !== 'dungeon') send(this.game, e, this.scenes.dungeon, this.scenes[place], place);
		Enemy[e].at.set(seen.x, seen.y, seen.z);
		if (raids(id) && !lost(who.gone, 'hand_r')) arm(this.game, Enemy[e]);
	}

	private lead(all: number[], folk: { name: string; at: number[] }[]): void {
		if (!all.length && !folk.length && !this.led) return;
		this.led = all.length + folk.length > 0;
		const names = [...all.map((e) => `${home(e)}\t${Enemy[e].kind}`), ...folk.map(({ name }) => name)];
		const at = all.flatMap((e) => {
			const foe = Enemy[e];
			const known = this.here.get(e)!;
			known.blows += Math.max(0, foe.struck - known.struck);
			known.shots += Math.max(0, foe.shots - known.loosed);
			[known.struck, known.loosed] = [foe.struck, foe.shots];
			const after = (this.game.fray?.mind(e)?.on ?? null) !== null;
			return [foe.at.x, foe.at.y, foe.at.z, foe.figure.rotation.y, foe.aimed, known.blows, foe.step, Number(after), known.shots, drawn(foe.draws), Number(foe.torch || !!foe.brand), Number(In[e] === 'dungeon')];
		});
		this.send(this.zone.lead(names, Float64Array.from([...at, ...folk.flatMap((f) => f.at)])));
	}

	/** Has one stand on its own feet here again. */
	private lose(e: number): void {
		const known = this.here.get(e);
		if (!known?.of) return;
		known.of = null;
		if (Enemy[e]) Enemy[e].level = this.game.lies[In[e]].ground;
	}

	/** Nobody else is there any more. */
	clear(): void {
		for (const e of this.here.keys()) this.lose(e);
		// The zone's raiders go on without this page, but for one that is after the player through a doorway. Before it has answered they are the page's own.
		for (const e of [...those(this.game, 'valley'), ...those(this.game, 'dungeon')]) {
			if (Side[e] !== 'foe' || !raids(home(e)) || Enemy[e].fallen || !(this.answered || this.stayed.has(home(e)))) continue;
			if (Hunts[e] || In[e] !== 'valley') this.stayed.add(home(e));
			else this.drops(e);
		}
		this.answered = false;
		for (const e of [...those(this.game, 'dungeon'), ...those(this.game, 'valley')]) Enemy[e].told = null;
		this.frights.clear();
		this.lord.parts();
		this.here.clear();
		this.parts();
		this.fates.clear();
		this.maimed.clear();
		this.tracks.clear();
		// Only a bag the zone was told of: the line is tried again and again.
		if (this.open) shuts(this.game, Carries.indexOf(this.open.pack));
		this.open = null;
		this.led = false;
	}
}
