import { corner, room, tidy, turn, under, type Grid, type Laid, type Size } from './grid';
import { itemdb, type HeldItem, type ItemsKept, type WornKept, npcdb } from './rows';
import { isKite, type KiteRef } from './kite';
import { isShield, type ShieldRef } from './shield';
import { isStaff, type StaffRef } from './staves';
export { isStaff };
import { isSigil, lends } from './sigil';
import { LOW, keen, life, whole } from './wear';
import { gloss, words } from './words';

export type Ref = keyof typeof itemdb;
/** So many of one thing. */
export interface Some {
	ref: Ref;
	count: number;
	print?: number;
	/** How worn it is, and the sigil bound to it. */
	wear?: number;
	sigil?: Ref;
}
/** Which photograph an old print is of, or which painting a portrait is, and the sigil that is bound to a piece. */
type Printed = HeldItem & { print?: number; sigil?: Ref; tipped?: Tipped };
export const printed = (item: HeldItem): number => (item as Printed).print ?? 0;
export const sigilOf = (item: HeldItem | undefined): Ref | undefined => (item as Printed | undefined)?.sigil;
/** What can be on a blade or an arrow. */
export type Tip = 'poison' | 'fire' | 'frost';
/** What is on a blade, and for how many more blows. */
export interface Tipped {
	of: Tip;
	left: number;
}
export const tippedOf = (item: HeldItem | undefined): Tipped | null => (item as Printed | undefined)?.tipped ?? null;
/** So many of one thing as a pack holds them. */
export const heldOf = ({ ref, count, print, wear = 0, sigil }: Some): HeldItem => ({ item_ref: ref, count, wear, tier: 0, ...(print !== undefined && { print }), ...(sigil && { sigil }) }) as Printed;
/** What sets one of its kind apart from the rest, as it lies about. */
export const own = (item: HeldItem | Some): Pick<Some, 'print' | 'wear' | 'sigil'> => {
	const { print, sigil, wear } = item as Printed;
	return { ...(print !== undefined && { print }), ...(wear && { wear }), ...(sigil && { sigil }) };
};

interface Effect {
	type: string;
	amount?: number;
	status_effect?: string;
	stacks?: number;
	turns?: number;
	percent?: number;
}
/** What the game reads of an item's row. */
export interface Kind {
	name: string;
	description: string;
	rarity: string;
	max_stack?: number;
	grid?: { width?: number; height?: number };
	equipment?: { slot: string; bonuses?: Readonly<Record<string, unknown>> };
	/** The spell that is read out of it. */
	spell?: { spell_ref: string; mana_cost?: number };
	stacking?: { pack_max?: number };
	use_effects?: readonly Effect[];
	variant?: { of_ref: string };
	food?: { heals?: number; restore_energy?: number; restore_mana?: number; regen_per_second?: number; regen_duration?: number; buff_effects?: readonly Effect[] };
	wear?: { life?: number; per_use?: number };
	buy_price?: number;
	sell_price?: number;
	/** Which school's spells it makes stronger, and by how much, as a share. */
	affinities?: readonly { element: string; magnitude: number }[];
	container?: { added_slots?: number };
}
/** Whether this page has a row of it, which one older than the zone may not. */
export const isItem = (ref: string): ref is Ref => Object.hasOwn(itemdb, ref);
export const kind = (ref: string): Kind => itemdb[ref as Ref];
/** What the player reads for one's name. */
export const nameFor = (ref: string): string => gloss(kind(ref).name);
/** How many rows the grid has before anything worn adds to it. */
export const ROWS = 6;
const OWN = npcdb.wayfarer.stats;
/** What is left of `harm` through `armour`: each ten of it halves what gets through. */
export const softened = (harm: number, armour: number): number => (harm * 10) / (10 + armour);

export const bonus = (ref: string, name: string): number => {
	const { bonuses } = kind(ref).equipment ?? {};
	return Number(bonuses?.[name] ?? (bonuses?.extra as Readonly<Record<string, number>> | undefined)?.[name] ?? 0);
};
/** How hard a sword cuts while keen, as a share of the one the player starts with, with a sigil bound to it if there is one. */
export const cuts = (ref: string, sigil?: Ref): number => 1 + (bonus(ref, 'attack') + lends(sigil, 'attack') - bonus(STARTS, 'attack')) * HARDER;
/** The player's attack at which a blow of theirs is worth one, and how much harder each point makes it. */
const EVEN = 6;
const HARDER = 0.15;
/** What a blade's steel is tinted. */
export const tint = (ref: string | null | undefined): number => (ref === 'crystal-sword' ? 0x9ad4ff : ref === 'bronze-sword' ? 0xe8b468 : 0xffffff);
/** How much health it gives back when used. */
export const heals = (ref: string): number => (kind(ref).use_effects?.reduce((n, e) => n + (e.type === 'heal' ? (e.amount ?? 0) : 0), 0) ?? 0) + (kind(ref).food?.heals ?? 0);
/** How much energy and how much mana taking it gives back. */
export const feeds = (ref: string): number => kind(ref).food?.restore_energy ?? 0;
export const inspires = (ref: string): number => kind(ref).food?.restore_mana ?? 0;
export const size = (ref: string): Size => [kind(ref).grid?.width ?? 1, kind(ref).grid?.height ?? 1];
/** The left hand, which has a shield or a kite, and the torch, which is in it too or stands in the shield: itemdb's is for walls, so its row does not say that it can be held. */
export const OFF = 'off_hand';
export const LIGHT = 'torch';
export const TORCH: Ref = 'wall-torch';
export const PHOTO: Ref = 'old-polaroid';
export const PORTRAIT: Ref = 'old-portrait';
/** A ring goes on either hand. */
export const RINGS = ['ring', 'ring_2'] as const;
/** Which kind of thing a place is for. */
export const fits = (on: string): string => (on === RINGS[1] ? RINGS[0] : on);
/** Where something that holds things is worn: on the back, under a cloak. */
export const CARRIED = 'pack';
export const slot = (ref: string): string | undefined => (ref === TORCH ? LIGHT : isSigil(ref) ? undefined : kind(ref).container ? CARRIED : kind(ref).equipment?.slot);
const most = (ref: string) => kind(ref).max_stack ?? kind(ref).stacking?.pack_max ?? 1;
/** How many cells what is worn adds to the grid. */
const holds = (worn: WornKept): number => Object.values(worn.by_slot).reduce((n, i) => n + (kind(i.item_ref)?.container?.added_slots ?? 0), 0);

export const SWORD = 'main_hand';
export const STARTS: Ref = 'iron-sword';
export const BOW: Ref = 'recurve-bow';
export const ARROW: Ref = 'arrow';
export const BROKEN: Ref = 'broken-arrow';
export const FLASK: Ref = 'fire-flask';

/** What the right hand may hold, in the order that R goes through it. */
const HOLDS = ['sword', 'bow', 'staff'] as const;
type Holds = (typeof HOLDS)[number];
const holding = (ref: string): Holds => (ref === BOW ? 'bow' : isStaff(ref) ? 'staff' : 'sword');

/** What has been picked up with the pointer. */
export interface Held {
	item: HeldItem;
	turned: boolean;
}

/** What the player carries and wears, held as the item protos hold it. */
export class Pack {
	readonly grid: Grid;
	readonly worn: WornKept;
	readonly kept: ItemsKept;
	hand: Held | null = null;
	/** What is laid here is called, if this is what a dead one has. */
	pile?: string;
	/** What here is their own, as it was when last looked at: the rest was put there. */
	theirs?: Some[];
	/** What there was no room for here, of the bow and arrows of one of the dead: it is still on them. */
	lacks: Some[] = [];
	/** What has been thrown down and does not lie on the floor yet. */
	readonly thrown: Some[] = [];
	/** What has left their hands and is still theirs, until it lies where the zone can be told of it. */
	readonly aloft: Some[] = [];
	/** What lies on the player's side of a trade with another player, which is theirs until that is done. */
	offered: Pack | null = null;
	/** What has just been found, to be told once. */
	readonly news: string[] = [];
	/** How many rows the grid has with nothing on the back. */
	private readonly bare_rows: number;

	constructor(kept?: ItemsKept) {
		this.grid = (kept?.grids.pack as Grid | undefined) ?? { width: 10, height: ROWS, placed: [] };
		this.worn = kept?.worn ?? { by_slot: { [SWORD]: { item_ref: STARTS, count: 1, wear: 0, tier: 0 } } };
		this.kept = { grids: { ...kept?.grids, pack: this.grid }, worn: this.worn };
		const added = this.added();
		this.bare_rows = Math.max(Math.min(ROWS, this.grid.height), this.grid.height - added);
		this.grid.height = Math.max(this.grid.height, this.bare_rows + added);
		// A save may be from when a torch was worn where shields are.
		const { by_slot } = this.worn;
		if (by_slot[OFF]?.item_ref === TORCH) {
			by_slot[LIGHT] = by_slot[OFF];
			delete by_slot[OFF];
		}
	}

	/** How many rows what is worn adds. */
	private added(): number {
		return Math.floor(holds(this.worn) / this.grid.width);
	}

	/**
	 * Sizes the grid to what is worn. What lies in rows that go is moved up into room above, largest first;
	 * if it will not all go, nothing changes and it returns false, unless `spill`, when what has no room is thrown down.
	 */
	refit(spill = false): boolean {
		const height = this.bare_rows + this.added();
		if (height >= this.grid.height) {
			this.grid.height = height;
			return true;
		}
		const low = (p: Laid) => p.y + turn(size(p.item.item_ref), p.turned)[1] > height;
		const kept: Grid = { ...this.grid, height, placed: this.grid.placed.filter((p) => !low(p)) };
		const area = (p: Laid) => size(p.item.item_ref)[0] * size(p.item.item_ref)[1];
		for (const p of this.grid.placed.filter(low).sort((a, b) => area(b) - area(a))) {
			const at = room(kept, size, p.item.item_ref);
			if (at) kept.placed.push({ item: p.item, ...at });
			else if (spill) this.thrown.push({ ref: p.item.item_ref as Ref, count: p.item.count, ...own(p.item) });
			else return false;
		}
		[this.grid.height, this.grid.placed] = [height, kept.placed];
		return true;
	}

	/** Puts `item` on in `on`, or takes off what is there for null, if the grid can be sized to it. */
	private put(on: string, item: HeldItem | null): boolean {
		const { by_slot } = this.worn;
		const was = by_slot[on];
		if (item) by_slot[on] = item;
		else delete by_slot[on];
		if (this.refit()) return true;
		if (was) by_slot[on] = was;
		else delete by_slot[on];
		this.refit();
		this.news.push(words('news.too_full', { item: nameFor((was ?? item)!.item_ref) }));
		return false;
	}

	count(ref: Ref): number {
		return this.grid.placed.reduce((n, { item }) => n + (item.item_ref === ref ? item.count : 0), 0);
	}

	/** Puts as many as there is room for on piles of the same, then wherever they fit. Returns how many are left over. */
	private stow(item: HeldItem): number {
		const { item_ref: ref } = item;
		let left = item.count;
		for (const { item: on } of this.grid.placed) {
			if (on.item_ref !== ref) continue;
			const fits = Math.min(left, most(ref) - on.count);
			on.count += fits;
			left -= fits;
		}
		while (left > 0) {
			const at = room(this.grid, size, ref);
			if (!at) break;
			const count = Math.min(left, most(ref));
			this.grid.placed.push({ item: { ...item, count }, ...at });
			left -= count;
		}
		return left;
	}

	/** Whether there is room for one more. */
	fits(ref: Ref): boolean {
		return this.grid.placed.some(({ item }) => item.item_ref === ref && item.count < most(ref)) || room(this.grid, size, ref) !== null;
	}

	/** Takes up to `count` in, and returns how many there was no room for. */
	add(ref: Ref, count = 1, print?: number, wear = 0, sigil?: Ref): number {
		const item: Printed = { item_ref: ref, count, wear, tier: 0, ...(print !== undefined && { print }), ...(sigil && { sigil }) };
		const left = this.stow(item);
		if (left < count && ref !== 'coin' && ref !== ARROW && ref !== BROKEN) this.news.push(words('news.found', { item: nameFor(ref) }));
		return left;
	}

	/** Moves as much of what lies here as `to` has room for. Returns how many. */
	give(laid: Laid, to: Pack): number {
		const { item } = laid;
		const left = to.add(item.item_ref as Ref, item.count, (item as Printed).print, item.wear, sigilOf(item));
		const moved = item.count - left;
		item.count = left;
		if (!left) this.remove(laid);
		return moved;
	}

	/** The same, but just as it is, and nothing is told of it. */
	hands(laid: Laid, to: Pack): number {
		const { item } = laid;
		const left = to.stow({ ...item });
		const moved = item.count - left;
		item.count = left;
		if (!left) this.remove(laid);
		return moved;
	}

	/** Takes all of it in, laid out anew where it would not go in otherwise. Returns what there is no room for. */
	holds(all: readonly HeldItem[]): Some[] {
		const area = ({ item_ref }: HeldItem) => size(item_ref)[0] * size(item_ref)[1];
		return [...all].sort((a, b) => area(b) - area(a)).flatMap((item) => {
			let count = this.stow({ ...item });
			if (count) {
				this.tidy();
				count = this.stow({ ...item, count });
			}
			return count ? [{ ref: item.item_ref as Ref, ...own(item), count }] : [];
		});
	}

	/** Takes back what is offered. */
	regains(): void {
		const { offered } = this;
		this.offered = null;
		if (offered) this.thrown.push(...this.holds(offered.grid.placed.map(({ item }) => item)));
	}

	/** Puts what lies here in `to`, which holds one thing, and takes in what was there. Moves nothing and returns false if there is no room for that. */
	swap(laid: Laid, to: Pack): boolean {
		const [was] = to.grid.placed;
		this.remove(laid);
		if (was && !to.give(was, this)) {
			this.grid.placed.push(laid);
			return false;
		}
		to.grid.placed.push({ item: laid.item, x: 0, y: 0, turned: false });
		return true;
	}

	private remove(laid: Laid): void {
		this.grid.placed.splice(this.grid.placed.indexOf(laid), 1);
	}

	/** Whether a torch is in hand, or stands in the shield. */
	get torch(): boolean {
		return !!this.worn.by_slot[LIGHT];
	}

	/** What shield is on the arm, if any. */
	get shield(): ShieldRef | null {
		const ref = this.worn.by_slot[OFF]?.item_ref;
		return isShield(ref) ? ref : null;
	}

	/** What kite is in the left hand, if any. */
	get kite(): KiteRef | null {
		const ref = this.worn.by_slot[OFF]?.item_ref;
		return isKite(ref) ? ref : null;
	}

	/** Takes a torch in hand, or in with the rest if there is one there. */
	light(): boolean {
		const item = { item_ref: TORCH, count: 1, wear: 0, tier: 0 };
		if (this.torch) {
			if (this.stow(item)) return false;
			this.news.push(words('news.torch_packed', { count: this.count(TORCH) }));
		} else this.worn.by_slot[LIGHT] = item;
		return true;
	}

	/** Lets go of the torch in hand, and takes a spare one out. */
	spend(): void {
		delete this.worn.by_slot[LIGHT];
		this.douse();
	}

	/** Puts the torch in hand away, or takes one out. Returns why not, if it cannot. */
	douse(): string | null {
		if (this.torch) return this.bare(LIGHT) ? null : words('news.no_room', { item: nameFor(TORCH) });
		const laid = this.grid.placed.find((p) => p.item.item_ref === TORCH);
		return laid && this.wear(laid) ? null : words('news.no_torch');
	}

	/** Binds a sigil to what is worn where that goes. Returns whether there was anything plain there. */
	marks(on: string, sigil: Ref): boolean {
		const item = this.worn.by_slot[on] as Printed | undefined;
		if (!item || item.sigil || (on === SWORD && this.bow)) return false;
		item.sigil = sigil;
		return true;
	}

	/** Has that be on the blade in hand for so many blows. */
	tips(of: Tip, left: number): void {
		const item = this.worn.by_slot[SWORD] as Printed | undefined;
		if (!item || this.bow || this.staff) return;
		if (left > 0) item.tipped = { of, left };
		else delete item.tipped;
	}

	/** Takes a piece out of the grid for good. */
	scrap(laid: Laid): void {
		this.remove(laid);
	}

	/** Lets go of the sword in hand. */
	disarm(): HeldItem | null {
		if (this.bow || this.staff) return null;
		const was = this.worn.by_slot[SWORD] ?? null;
		delete this.worn.by_slot[SWORD];
		return was;
	}

	/** Takes a sword back in hand, or in with the rest if there is one there. Returns whether there was room. */
	rearm(item: HeldItem): boolean {
		if (this.worn.by_slot[SWORD]) return !this.stow(item);
		this.worn.by_slot[SWORD] = item;
		return true;
	}

	/** Takes one away, if there is one. */
	take(ref: string): boolean {
		return this.part(ref) !== null;
	}

	/** The same, and gives what it took it from. */
	part(ref: string): HeldItem | null {
		// The smallest pile first, so that piles do not multiply.
		const from = this.grid.placed.filter((p) => p.item.item_ref === ref).sort((a, b) => a.item.count - b.item.count)[0];
		if (!from) return null;
		if (!--from.item.count) this.remove(from);
		return from.item;
	}

	/** Makes one good arrow of two broken ones. */
	bind(): boolean {
		if (this.count(BROKEN) < 2) return false;
		for (let i = 0; i < 2; i++) this.take(BROKEN);
		if (!this.add(ARROW)) return true;
		this.add(BROKEN, 2);
		return false;
	}

	/** Pays so many coins, or none if there are not as many. */
	pay(much: number): boolean {
		if (this.count('coin') < much) return false;
		for (let i = 0; i < much; i++) this.take('coin');
		return true;
	}

	/** What lies on the cell that `x`, `y` is in. */
	at(x: number, y: number): Laid | undefined {
		return under(this.grid, size, Math.floor(x), Math.floor(y), [1, 1])[0];
	}

	/** Where what is in the hand would go with its middle at `x`, `y`, and what is in the way there. */
	landing(x: number, y: number): { x: number; y: number; size: Size; onto: Laid | null; does: 'fits' | 'swaps' | 'piles' | 'blocked' } | null {
		if (!this.hand) return null;
		const { item, turned } = this.hand;
		const on = this.at(x, y);
		const cells = turn(size(item.item_ref), turned);
		if (on && on.item.item_ref === item.item_ref && on.item.count < most(item.item_ref)) return { x: on.x, y: on.y, size: cells, onto: on, does: 'piles' };
		const [cx, cy] = corner(this.grid, x, y, cells);
		const all = under(this.grid, size, cx, cy, cells);
		return { x: cx, y: cy, size: cells, onto: all[0] ?? null, does: all.length > 1 ? 'blocked' : all.length ? 'swaps' : 'fits' };
	}

	/** Picks up what is at a point of the grid, or puts down what is in the hand there. */
	click(x: number, y: number): void {
		const to = this.landing(x, y);
		if (!this.hand || !to) {
			const on = this.at(x, y);
			if (!on) return;
			this.remove(on);
			this.hand = { item: on.item, turned: on.turned };
			return;
		}
		const { item, turned } = this.hand;
		if (to.does === 'blocked') return;
		if (to.does === 'piles') {
			const fits = Math.min(item.count, most(item.item_ref) - to.onto!.item.count);
			to.onto!.item.count += fits;
			item.count -= fits;
			if (!item.count) this.hand = null;
			return;
		}
		if (to.onto) this.remove(to.onto);
		this.grid.placed.push({ item, x: to.x, y: to.y, turned });
		this.hand = to.onto && { item: to.onto.item, turned: to.onto.turned };
	}

	/** Lays one of what is in the hand at a point of the grid: where nothing is, or on a pile of just the same with room. Returns whether it could. */
	lay(x: number, y: number): boolean {
		if (!this.hand) return false;
		const { item, turned } = this.hand;
		const { item_ref: ref } = item;
		const on = this.at(x, y);
		if (on) {
			const [a, b] = [on.item, item].map(own);
			if (on.item.item_ref !== ref || on.item.count >= most(ref) || printed(on.item) !== printed(item) || a.wear !== b.wear || a.sigil !== b.sigil) return false;
			on.item.count++;
		} else {
			const cells = turn(size(ref), turned);
			const [cx, cy] = corner(this.grid, x, y, cells);
			if (under(this.grid, size, cx, cy, cells).length) return false;
			this.grid.placed.push({ item: { ...item, count: 1 }, x: cx, y: cy, turned });
		}
		if (!--item.count) this.hand = null;
		return true;
	}

	/** Takes half of what lies at a point of the grid into the empty hand, rounded up. */
	halve(x: number, y: number): void {
		const on = this.at(x, y);
		if (this.hand || !on) return;
		const count = Math.ceil(on.item.count / 2);
		this.hand = { item: { ...on.item, count }, turned: on.turned };
		on.item.count -= count;
		if (!on.item.count) this.remove(on);
	}

	/** Picks up what is worn in a slot, or puts on what is in the hand. The sword only leaves the hand for another. */
	clickWorn(on: string): void {
		const { by_slot } = this.worn;
		const was = by_slot[on];
		if (this.hand) {
			if (slot(this.hand.item.item_ref) !== fits(on) || !this.put(on, this.hand.item)) return;
		} else if (!was || on === SWORD || !this.put(on, null)) return;
		this.hand = was ? { item: was, turned: false } : null;
	}

	/** Puts on what lies in the grid, in place of what is worn there. */
	wear(laid: Laid): boolean {
		const place = slot(laid.item.item_ref);
		if (!place) return false;
		const to = place === RINGS[0] ? (RINGS.find((on) => !this.worn.by_slot[on]) ?? place) : place;
		const was = this.worn.by_slot[to];
		this.remove(laid);
		if (!this.put(to, laid.item)) {
			this.grid.placed.push(laid);
			return false;
		}
		if (!was || !this.stow(was)) return true;
		this.put(to, was);
		if (under(this.grid, size, laid.x, laid.y, turn(size(laid.item.item_ref), laid.turned)).length) this.stow(laid.item);
		else this.grid.placed.push(laid);
		return false;
	}

	/** Takes off what is worn, if there is room for it. */
	bare(from: string): boolean {
		const was = this.worn.by_slot[from];
		if (!was || from === SWORD || !this.put(from, null)) return false;
		if (!this.stow(was)) return true;
		this.put(from, was);
		return false;
	}

	turn(): void {
		if (this.hand) this.hand.turned = !this.hand.turned;
	}

	tidy(): void {
		tidy(this.grid, size);
	}

	throw(): void {
		if (!this.hand) return;
		const { item } = this.hand;
		this.thrown.push({ ref: item.item_ref as Ref, count: item.count, ...own(item) });
		this.hand = null;
	}

	/** Puts away what is in the hand, or throws down what there is no room for. */
	shut(): void {
		if (!this.hand) return;
		this.hand.item.count = this.stow({ ...this.hand.item });
		if (this.hand.item.count) this.throw();
		this.hand = null;
	}

	/** What all that is worn adds up to. */
	total(name: string): number {
		return Object.values(this.worn.by_slot).reduce((n, i) => n + bonus(i.item_ref, name) + lends(sigilOf(i), name), 0);
	}

	/** What there is in the right hand to strike with, if anything: a sword, or a staff. */
	get sword(): string | null {
		return this.bow ? null : (this.worn.by_slot[SWORD]?.item_ref ?? null);
	}

	/** Whether a bow is in hand instead. */
	get bow(): boolean {
		return this.worn.by_slot[SWORD]?.item_ref === BOW;
	}

	/** What staff there is in hand, if any. */
	get staff(): StaffRef | null {
		const ref = this.worn.by_slot[SWORD]?.item_ref;
		return isStaff(ref) ? ref : null;
	}

	/** What is next to be taken in hand of what the pack has: a sword, a bow and a staff follow one another. */
	other(): Laid | undefined {
		const ref = this.worn.by_slot[SWORD]?.item_ref;
		const now = HOLDS.indexOf(ref ? holding(ref) : 'sword');
		return [1, 2].flatMap((n) => this.arms(HOLDS[(now + n) % HOLDS.length])[0] ?? [])[0];
	}

	/** Takes that in hand. Returns why not, if it cannot. */
	change(): string | null {
		const laid = this.other();
		if (!laid) return this.bow || this.staff ? words('news.no_sword') : words('news.no_bow');
		return this.wear(laid) ? null : words('news.no_room', { item: nameFor(this.worn.by_slot[SWORD].item_ref) });
	}

	/** Wears what is in a slot. Returns what it was, if that was the end of it: a sword only goes blunt. */
	tire(on: string, much: number): Ref | null {
		const { by_slot } = this.worn;
		const item = by_slot[on];
		const most = item ? life(item.item_ref) : 0;
		if (!most) return null;
		const ref = item.item_ref as Ref;
		const was = whole(item);
		item.wear = Math.min(most, item.wear + Math.ceil(much * (kind(ref).wear?.per_use ?? 1)));
		const left = whole(item);
		const blunts = on === SWORD && holding(ref) === 'sword';
		if (was > LOW && left <= LOW && left > 0) this.news.push(words(blunts ? 'news.blunt' : 'news.worn', { item: nameFor(ref) }));
		if (left > 0 || blunts) return null;
		delete by_slot[on];
		this.refit(true);
		this.news.push(words(kind(ref).name.endsWith('s') ? 'news.broke_pair' : 'news.broke', { item: nameFor(ref) }));
		if (on === SWORD) {
			const [sword] = this.arms('sword');
			if (sword) this.wear(sword);
		}
		return ref;
	}

	/** The least worn of a tool in the pack. */
	tool(ref: Ref): Laid | undefined {
		return this.grid.placed.filter(({ item }) => item.item_ref === ref).sort((a, b) => a.item.wear - b.item.wear)[0];
	}

	/** Wears a tool in the pack. Returns whether anything is left of it. */
	dent(laid: Laid, much: number): boolean {
		const { item } = laid;
		const most = life(item.item_ref);
		if (!most) return true;
		const name = nameFor(item.item_ref);
		const was = whole(item);
		item.wear = Math.min(most, item.wear + Math.round(much * (kind(item.item_ref).wear?.per_use ?? 1)));
		const left = whole(item);
		if (was > LOW && left <= LOW && left > 0) this.news.push(words('news.worn', { item: name }));
		if (left > 0) return true;
		this.remove(laid);
		this.news.push(words('news.broke', { item: name }));
		return false;
	}

	/** The swords, bows or staffs that are put away, the best first. */
	private arms(of: Holds): Laid[] {
		const worth = ({ item: { item_ref: ref } }: Laid) => bonus(ref, of === 'staff' ? 'spell_power' : 'attack');
		return this.grid.placed.filter(({ item }) => slot(item.item_ref) === SWORD && holding(item.item_ref) === of).sort((a, b) => worth(b) - worth(a));
	}

	/** All that makes the player's blows harder, their own by the row of the wayfarer with it. */
	get attack(): number {
		return OWN.attack + this.total('attack');
	}

	/** The same against those of others. */
	get armour(): number {
		return OWN.defense + this.total('armor');
	}

	/** How hard the sword in hand cuts, as a share of the one the player starts with. */
	get edge(): number {
		if (!this.sword) return 1;
		const sharp = this.staff ? 1 : keen(whole(this.worn.by_slot[SWORD]));
		return (1 + (this.attack - EVEN) * HARDER) * sharp;
	}

	/** What is left of a blow once what is worn has taken its part. */
	soften(harm: number): number {
		return Math.max(1, Math.round(softened(harm, this.armour)));
	}
}
