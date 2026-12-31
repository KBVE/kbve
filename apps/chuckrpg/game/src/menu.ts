import { NoColorSpace, type ShaderMaterial } from 'three';
import { raw, restores, type Boons } from './boons';
import type { Game } from './game';
import { type Pack, BROKEN, FLASK, LIGHT, OFF, PHOTO, PORTRAIT, SWORD, feeds, fits, heals, inspires, kind, nameFor, printed, slot, tint, type Ref } from './pack';
import type { Pointer } from './pointers';
import { SCRAPES } from './stone';
import { stows, wants } from './craft';
import { opened } from './smithing';
import type { Store } from './store';
import type { HeldItem } from './rows';
import { across, all, change, goes, landing, reaching, suits, type Other, type Place } from './trade';
import { isKite } from './kite';
import { inside, shutter } from './frame';
import { said } from './ally';
import { buy, offered, price, sell, type Shop } from './shop';
import { lays, takes, tally } from './tally';
import { TIPS, offered as tipped, tip } from './tips';
import { STRIP, strip, tabAt, type Tab } from './tabs';
import { roomier, type Trait } from './traits';
import { words } from './words';

type Has = Pick<Game, 'pack' | 'life' | 'menu'> & { energy?: Store; mana?: Store; boons?: Boons; blade?: Game['blade']; outfit?: Game['outfit']; photo?: Game['photo']; rage?: Game['rage']; skills?: Game['skills']; tipped?: Game['tipped']; scrapes?: boolean; flings?: boolean; reads?: Ref | null; stage: { canvas: { width: number; height: number } } };

/** A cell of the grid, in the picture's pixels: a quarter of an item's picture, whose dots are half a pixel there, so what has two cells each way is drawn as it is. */
export const CELL = 16;
const PAD = 14;
/** Over what is worn, under it all, and between what is worn and what is carried; and the same where there is no room for that. */
const [ROOMY, TIGHT] = [[38, 30, 30], [26, 16, 24]];
/** What is told of the thing pointed at, beside the grid: how wide that is, and how high it has to be. */
const PANE = { w: 200, h: 214 };
/** Where each slot lies, in cells: left, top, width and height. */
export const SLOTS: Record<string, [x: number, y: number, w: number, h: number]> = { main_hand: [0, 0, 2, 3], hands: [0, 3, 2, 2], ring: [0, 5, 1, 1], ring_2: [1, 5, 1, 1], head: [2, 0, 2, 2], chest: [2, 2, 2, 3], torch: [2, 5, 2, 1], neck: [4, 0, 2, 1], back: [4, 1, 2, 3], legs: [4, 4, 2, 2], off_hand: [6, 0, 2, 3], feet: [6, 3, 2, 2], pack: [6, 5, 2, 1] };
const WIDE = 8;
/** How high what is worn is, in cells, and how far apart the two who trade are, in the picture's pixels. */
const TALL = 6;
const APART = 28;
/** How high what is told under the other player's offer is, and where in it one agrees, in the picture's pixels. */
const DEAL = { h: 92, y: 40, button: 22 };
/** Where someone else wears a thing: where the player does, or what a horse has. */
const theirs = (on: Place['on']) => (on === 'saddle' ? [0, 0, 3, 2] : SLOTS[on]) as [x: number, y: number, w: number, h: number];

/** Where the pack is drawn in a picture so large: its panel, its slots and its grid. Beside someone else each has a side, the player the left, with what they wear over what they carry, or what they offer another player. */
export function layout(width: number, height: number, cells: { width: number; height: number }, other?: { width: number; height: number }, slots: readonly Place['on'][] = [], offer?: { width: number; height: number }) {
	const under = other ? 0 : STRIP;
	const top = offer?.height ?? TALL;
	const rows = (below: number) => (other ? Math.max(top * CELL + below + cells.height * CELL, (slots.length ? TALL * CELL + below : 0) + other.height * CELL + (offer ? DEAL.h : 0)) : cells.height * CELL);
	const tall = ([head, foot, below]: number[]) => head + Math.max(PANE.h, rows(below)) + foot;
	const gaps = tall(ROOMY) + under > height - 14 ? TIGHT : ROOMY;
	const [HEAD, FOOT, BELOW] = [gaps[0] + under, gaps[1], gaps[2]];
	const [mine, their] = [Math.max(WIDE, cells.width) * CELL, Math.max(WIDE, other?.width ?? 0) * CELL];
	const held = other ? PAD * 4 + mine + APART + their : PAD * 4 + (WIDE + cells.width) * CELL;
	const [w, h] = [held + Math.min(PANE.w, width - 14 - held), tall(gaps) + under];
	const [x, y] = [Math.round((width - w) / 2), Math.round((height - h) / 2)];
	const worn = { x: x + PAD, y: y + HEAD };
	const low = worn.y + top * CELL + BELOW;
	const grid = other ? { x: worn.x, y: low } : { x: x + PAD * 2 + WIDE * CELL, y: worn.y };
	const side = { x: worn.x + mine + APART, y: worn.y, w: their };
	const pane = { x: x + held - PAD, y: y + HEAD, w: w - held, h: h - HEAD - FOOT };
	const tack = (on: Place['on']) => (([tx, ty, tw, th]) => ({ x: side.x + tx * CELL, y: side.y + ty * CELL, w: tw, h: th }))(theirs(on));
	return { x, y, w, h, tabs: other ? null : strip({ x, y, w, h }), foot: y + h - Math.round(FOOT / 3) - 1, worn, pane, shut: shutter({ x, y, w, h }), grid, side, other: { x: side.x, y: slots.length ? low : side.y }, tack, agree: offer && other ? { x: side.x, y: side.y + other.height * CELL + DEAL.y, w: their, h: DEAL.button } : null };
}

type Over = { cell: [number, number] } | { offer: [number, number] } | 'agree' | { theirs: [number, number] } | { tack: number } | { slot: string } | `tab ${Tab}` | 'panel' | 'shut' | 'outside';

/** What the pointer is over. */
export function over({ menu, pack, stage }: Has): Over {
	if (!menu) return 'outside';
	const bag = menu.with?.pack.grid;
	const offer = menu.with?.table?.mine.grid;
	const at = layout(stage.canvas.width, stage.canvas.height, pack.grid, bag, menu.with?.slots?.map(({ on }) => on), offer);
	if (inside(at.shut, menu.x, menu.y)) return 'shut';
	const tab = at.tabs && tabAt(at.tabs, menu.x, menu.y);
	if (tab) return `tab ${tab}`;
	if (at.agree && inside(at.agree, menu.x, menu.y)) return 'agree';
	const [cx, cy] = [(menu.x - at.grid.x) / CELL, (menu.y - at.grid.y) / CELL];
	if (cx >= 0 && cy >= 0 && cx < pack.grid.width && cy < pack.grid.height) return { cell: [cx, cy] };
	const [ox, oy] = [(menu.x - at.other.x) / CELL, (menu.y - at.other.y) / CELL];
	if (bag && ox >= 0 && oy >= 0 && ox < bag.width && oy < bag.height) return { theirs: [ox, oy] };
	const tack = (menu.with?.slots ?? []).findIndex(({ on }) => {
		const b = at.tack(on);
		return menu.x >= b.x && menu.y >= b.y && menu.x < b.x + b.w * CELL && menu.y < b.y + b.h * CELL;
	});
	if (tack >= 0) return { tack };
	const [sx, sy] = [(menu.x - at.worn.x) / CELL, (menu.y - at.worn.y) / CELL];
	if (offer && sx >= 0 && sy >= 0 && sx < offer.width && sy < offer.height) return { offer: [sx, sy] };
	const on = !offer && Object.entries(SLOTS).find(([, [x, y, w, h]]) => sx >= x && sy >= y && sx < x + w && sy < y + h);
	if (on) return { slot: on[0] };
	return menu.x >= at.x && menu.y >= at.y && menu.x < at.x + at.w && menu.y < at.y + at.h ? 'panel' : 'outside';
}

/** What is lit under the pointer: a place, or a thing by the cell it lies from. */
export function lit(game: Has): string | null {
	const on = over(game);
	if (typeof on === 'string') return on === 'shut' || on === 'agree' || on.startsWith('tab ') ? on : null;
	if ('offer' in on) {
		const laid = game.menu!.with!.table!.mine.at(...on.offer);
		return laid ? `offer ${laid.x} ${laid.y}` : null;
	}
	if ('slot' in on) return `slot ${on.slot}`;
	if ('tack' in on) return `tack ${on.tack}`;
	const laid = 'theirs' in on ? game.menu!.with!.pack.at(...on.theirs) : game.pack.at(...on.cell);
	return laid ? `${'theirs' in on ? 'theirs' : 'mine'} ${laid.x} ${laid.y}` : null;
}

/** What lies under the pointer, worn or carried. */
export function pointed(game: Has): HeldItem | null {
	const on = over(game);
	if (typeof on === 'string') return null;
	if ('theirs' in on) return game.menu?.with?.pack.at(...on.theirs)?.item ?? null;
	if ('offer' in on) return game.menu?.with?.table?.mine.at(...on.offer)?.item ?? null;
	if ('tack' in on) return game.menu?.with?.slots?.[on.tack].pack.grid.placed[0]?.item ?? null;
	return ('slot' in on ? game.pack.worn.by_slot[on.slot] : game.pack.at(...on.cell)?.item) ?? null;
}

/** What H reaches for, in order. */
const POTIONS: Ref[] = ['potion', 'vitality-potion'];

/** Has what is now worn tell on the player. */
export function dress({ blade, energy, life, mana, outfit, pack, skills }: Has): void {
	const more = (of: Trait) => (skills ? roomier(skills, of) : 0);
	life.bolster(pack.total('health') + more('strength'));
	mana?.bolster(pack.total('mana') + more('intelligence'));
	energy?.bolster(pack.total('energy') + more('agility'));
	outfit?.(Object.values(pack.worn.by_slot).map((i) => i.item_ref));
	if (blade) (blade.material as ShaderMaterial).uniforms.uTint.value.setHex(tint(pack.sword), NoColorSpace);
}

/** How much health, energy and mana one gives: all there is room for of what makes whole. */
const worth = (ref: string): [health: number, energy: number, mana: number] => (restores(ref) ? [Infinity, Infinity, Infinity] : [heals(ref), feeds(ref), inspires(ref)]);

/** How much rage there is in a draught of it. */
const MADDENS = 0.5;

function use({ boons, energy, life, mana, pack, rage }: Has, ref: string): void {
	const [health, strength, magic] = worth(ref);
	const took = [life.heal(health), energy?.fill(strength), mana?.fill(magic), boons?.take(ref, life)];
	if (!took.some(Boolean)) return;
	pack.take(ref);
	if (ref === 'rage-draught') rage?.adds(MADDENS);
	if (boons && raw(ref)) pack.news.push(words('news.boon_sickens'));
}

/** Drinks whatever potion there is, if it would help. */
export function drink(game: Has): void {
	const ref = POTIONS.find((p) => game.pack.count(p));
	if (ref) use(game, ref);
}

/** Opens the pack with the pointer in its middle, or shuts it. */
export function toggle(game: Has, other?: Other): void {
	game.photo = null;
	const { width, height } = game.stage.canvas;
	if (game.menu) {
		game.pack.shut();
		game.menu.with?.after?.();
	}
	const table = game.menu?.with?.table;
	game.menu = game.menu ? null : { x: width / 2, y: height / 2, ...(other && { with: other }) };
	table?.leaves();
}

/** Does something with what is theirs: what is taken is from them, and what is put there laid down. */
const trades = <T>({ dead, from, pack }: Other, does: () => T): T => {
	const pile = dead ? (pack.pile ??= tally.calls()) : undefined;
	return from ? takes(from, does, '', pile) : lays(does, pile);
};

/** Takes all there is room for of theirs. */
export function takeAll(game: Has): void {
	const other = game.menu?.with;
	if (!other || other.shop || other.table || game.pack.hand) return;
	const took = takes(other.from, () => all(other.pack, game.pack), '', other.pack.pile);
	game.pack.news.push(...took.map((some) => words('news.taken', { some: said(some) })));
	if (other.pack.grid.placed.length) game.pack.news.push(words('news.no_room_rest'));
	other.after?.();
}

export function point({ menu, stage }: Has, dx: number, dy: number): void {
	if (!menu) return;
	menu.x = Math.max(0, Math.min(stage.canvas.width - 1, menu.x + dx));
	menu.y = Math.max(0, Math.min(stage.canvas.height - 1, menu.y + dy));
}

/** Puts down the picture that is being looked at, if there is one. */
function away(game: Has): boolean {
	const was = game.photo ?? null;
	game.photo = null;
	return was !== null;
}

/** Picks up, puts down, or throws down what is held outside the panel. Returns the page that is asked for, if one is. */
export function click(game: Has): Tab | void {
	if (away(game)) return;
	const on = over(game);
	if (on === 'shut') toggle(game);
	else if (on === 'outside') game.pack.throw();
	else if (on === 'agree') game.menu!.with!.table!.agrees();
	else if (typeof on === 'string') return on === 'panel' ? undefined : (on.slice('tab '.length) as Tab);
	else {
		const { shop, table } = game.menu?.with ?? {};
		// What the other player offers is theirs until both agree.
		if (table && 'theirs' in on) return;
		if ('offer' in on) across(game.pack, table!.mine, ...on.offer);
		else if (shop && 'theirs' in on) {
			if (game.pack.hand) deal(game, shop);
			else game.menu!.ware = game.menu!.with!.pack.at(...on.theirs);
		} else if ('theirs' in on) {
			const other = game.menu!.with!;
			trades(other, () => across(game.pack, other.pack, ...on.theirs));
			other.after?.();
		} else if ('tack' in on) {
			const other = game.menu!.with!;
			if (lays(() => change(game.pack, other.slots![on.tack]))) other.after?.();
		} else if ('slot' in on) game.pack.clickWorn(on.slot);
		else game.pack.click(...on.cell);
		dress(game);
	}
}

/** Does something where the pointer is, if that is a cell whose things the player may move: not a ware, nor what another player offers. Returns null where it is not. */
function there<T>(game: Has, does: (pack: Pack, x: number, y: number) => T): T | null {
	const on = over(game);
	const other = game.menu?.with;
	if (typeof on === 'string') return null;
	if ('cell' in on) return does(game.pack, ...on.cell);
	if ('offer' in on) return reaching(game.pack, other!.table!.mine, (of) => does(of, ...on.offer));
	if (!('theirs' in on) || other!.shop || other!.table) return null;
	const done = trades(other!, () => reaching(game.pack, other!.pack, (of) => does(of, ...on.theirs)));
	other!.after?.();
	return done;
}

/** Lays one of what is in the hand where the pointer is. Returns whether it could. */
export const lay = (game: Has): boolean => !!game.pack.hand && there(game, (pack, x, y) => pack.lay(x, y)) === true;

/** Takes half of the pile that the pointer is over in the hand, or does as a click does where that is full or there is none to halve. */
export function halve(game: Has): Tab | void {
	const on = over(game);
	if (game.photo || game.pack.hand || typeof on === 'string' || 'slot' in on || 'tack' in on) return click(game);
	there(game, (pack, x, y) => pack.halve(x, y));
}

/** How far the pointer has to have gone for what it lifted to be dragged rather than clicked on, in the picture's pixels. */
const DRAGS = 6;

/** What letting go of the button does. What was dragged `from` a place is put down, and what was only clicked on stays in the hand. A ware is paid for when it is let go where it lies, or on the player's own side. */
export function drop(game: Has, from: { x: number; y: number } | null): void {
	const { menu, pack } = game;
	if (!menu) return;
	const on = over(game);
	const { ware } = menu;
	if (ware) {
		menu.ware = undefined;
		const kept = typeof on !== 'string' && ('theirs' in on ? menu.with!.pack.at(...on.theirs) === ware : !('tack' in on));
		if (kept) deal(game, menu.with!.shop!, ware);
		return dress(game);
	}
	if (!from || !pack.hand || Math.hypot(menu.x - from.x, menu.y - from.y) < DRAGS) return;
	if (typeof on !== 'string' || on === 'outside') click(game);
}

/** Sells it, and has it go once it is paid for. */
const sells = ({ pack }: Has, shop: Shop, item: HeldItem, goes: () => void): void =>
	tally.deed('sold', shop.ref, () => {
		const { told, sold } = sell(shop, pack, item);
		pack.news.push(told);
		if (sold) goes();
	});

/** Buys what lies there, or sells what is in the hand. */
function deal(game: Has, shop: Shop, laid?: ReturnType<Pack['at']>): void {
	const { pack } = game;
	if (pack.hand) {
		const { item } = pack.hand;
		sells(game, shop, item, () => (pack.hand = null));
	} else if (laid) pack.news.push(tally.deed('bought', shop.ref, () => buy(pack, laid)));
}

/** Whether there is moss on one to be scraped off, and all it takes. */
const scraped = ({ pack }: Has, ref: string) => SCRAPES.inputs?.[0].item_ref === ref && !wants(SCRAPES, (r) => pack.count(r)).length;

/** What act() would do with what the pointer is over. */
export function offer(game: Has): string | null {
	const [on, item] = [over(game), pointed(game)];
	if (!item || game.pack.hand || typeof on === 'string') return null;
	const { shop, table } = game.menu?.with ?? {};
	if (table) return 'theirs' in on ? null : words('offer' in on ? 'offers.take_back' : 'offers.lay');
	if (shop && 'theirs' in on) return words('offers.buy', { price: price(item.item_ref as Ref) * item.count });
	if (shop && 'cell' in on) {
		const each = offered(shop, item.item_ref as Ref);
		return each === null ? null : words('offers.sell', { price: each * item.count });
	}
	const place = 'tack' in on ? game.menu!.with!.slots![on.tack] : null;
	if (place) return place.on === SWORD ? null : words('offers.take_off');
	if (!('slot' in on) && game.menu?.with?.slots?.some((s) => suits(item.item_ref, s))) return words(slot(item.item_ref) === SWORD ? 'offers.arm' : 'offers.put_on_them');
	if ('theirs' in on) return words('offers.take');
	if ('cell' in on && game.menu?.with) return words('offers.give');
	if ('slot' in on) return on.slot === SWORD ? null : on.slot === LIGHT ? words('offers.put_away') : words('offers.take_off');
	const to = slot(item.item_ref);
	if (to) return to === SWORD || to === LIGHT || isKite(item.item_ref) ? words('offers.in_hand') : to === OFF ? words('offers.on_arm') : words('offers.put_on');
	if (item.item_ref === PHOTO || item.item_ref === PORTRAIT) return words('offers.look');
	if (item.item_ref === BROKEN) return game.pack.count(BROKEN) > 1 ? words('offers.bind') : null;
	if (TIPS[item.item_ref as Ref]) return tipped(game, item.item_ref as Ref);
	if (kind(item.item_ref).spell) return words('offers.read');
	if (scraped(game, item.item_ref)) return words('offers.scrape');
	const { boons, energy, life, mana } = game;
	const [health, strength, magic] = worth(item.item_ref);
	const short = (s: Store | undefined, much: number) => much > 0 && !!s && s.now < s.most;
	const helps = (health > 0 && life.now < life.most) || short(energy, strength) || short(mana, magic) || boons?.helps(item.item_ref);
	return helps ? words('offers.use') : null;
}

/** Whether what is in the hand could not be put down where the pointer is. */
function refused({ menu, pack }: Has, on: Exclude<Over, string>, ref: Ref): boolean {
	const other = menu?.with;
	if ('slot' in on) return slot(ref) !== fits(on.slot);
	if ('offer' in on) return landing(pack, other!.table!.mine, ...on.offer)?.does === 'blocked';
	if ('theirs' in on && other!.table) return true;
	if ('tack' in on) return !goes(ref, other!.slots![on.tack].on);
	if ('cell' in on) return pack.landing(...on.cell)?.does === 'blocked';
	return other!.shop ? offered(other!.shop, ref) === null : landing(pack, other!.pack, ...on.theirs)?.does === 'blocked';
}

/** What the pointer shows it would do where it is. */
export function shows(game: Has): Pointer {
	const [on, item, other] = [over(game), pointed(game), game.menu?.with];
	if (typeof on === 'string') return on === 'shut' || on === 'agree' || on.startsWith('tab ') ? 'click' : 'normal';
	const { hand } = game.pack;
	if (hand) return refused(game, on, hand.item.item_ref as Ref) ? 'no' : other?.shop && 'theirs' in on ? 'trade' : 'normal';
	if (!item) return 'normal';
	if (!offer(game)) return 'look';
	if ('slot' in on || 'tack' in on) return 'take';
	if (other?.shop) return 'trade';
	if (other) return other.slots?.some((s) => suits(item.item_ref, s)) ? 'equip' : other.dead && 'theirs' in on ? 'body' : 'take';
	if (slot(item.item_ref)) return 'equip';
	return item.item_ref === PHOTO || item.item_ref === PORTRAIT ? 'look' : 'use';
}

/** Puts on, takes off or uses what the pointer is over. */
export function act(game: Has): void {
	if (away(game)) return;
	const on = over(game);
	if (!offer(game) || typeof on === 'string') return;
	const other = game.menu?.with;
	if (other?.table) {
		const { mine } = other.table;
		const [from, to, at] = 'offer' in on ? [mine, game.pack, on.offer] : [game.pack, mine, (on as { cell: [number, number] }).cell];
		const laid = from.at(...at)!;
		if (!from.hands(laid, to)) game.pack.news.push(words('news.no_room', { item: nameFor(laid.item.item_ref) }));
	} else if (other?.shop && 'theirs' in on) deal(game, other.shop, other.pack.at(...on.theirs));
	else if (other?.shop && 'cell' in on) {
		const laid = game.pack.at(...on.cell)!;
		sells(game, other.shop, laid.item, () => {
			for (let n = laid.item.count; n > 0; n--) game.pack.take(laid.item.item_ref);
		});
	} else if (other && 'tack' in on) {
		const { pack } = other.slots![on.tack];
		const told = game.pack.news.length;
		const moved = lays(() => pack.give(pack.grid.placed[0], game.pack));
		game.pack.news.length = told;
		if (!moved) game.pack.news.push(words('news.no_room', { item: nameFor(pointed(game)!.item_ref) }));
		other.after?.();
	} else if (other && ('theirs' in on || 'cell' in on)) {
		const [from, cell]: [Pack, [number, number]] = 'theirs' in on ? [other.pack, on.theirs] : [game.pack, on.cell];
		const laid = from.at(...cell)!;
		const worn = other.slots?.find((s) => suits(laid.item.item_ref, s));
		const to = worn?.pack ?? ('theirs' in on ? game.pack : other.pack);
		const told = game.pack.news.length;
		const moved = trades(other, () => (worn ? from.swap(laid, to) : from.give(laid, to)));
		game.pack.news.length = told;
		if (to !== game.pack) to.news.length = 0;
		if (!moved) game.pack.news.push(words('news.no_room', { item: nameFor((worn ? to.grid.placed[0] : laid).item.item_ref) }));
		other.after?.();
	} else if ('slot' in on) game.pack.bare(on.slot);
	else if ('cell' in on) {
		const laid = game.pack.at(...on.cell)!;
		if (laid.item.item_ref === PHOTO) game.photo = { of: PHOTO, print: printed(laid.item) };
		else if (laid.item.item_ref === PORTRAIT) game.photo = { of: PORTRAIT, print: printed(laid.item) };
		else if (laid.item.item_ref === BROKEN) game.pack.bind();
		else if (TIPS[laid.item.item_ref as Ref]) tip(game, laid.item.item_ref as Ref);
		else if (slot(laid.item.item_ref)) game.pack.wear(laid);
		else if (opened(laid.item.item_ref)) {
			const within = opened(laid.item.item_ref)!;
			if (game.pack.take(laid.item.item_ref)) stows(game.pack, [within]);
		} else if (laid.item.item_ref === FLASK) {
			game.flings = true;
			toggle(game);
		}
		else if (kind(laid.item.item_ref).spell || scraped(game, laid.item.item_ref)) {
			if (kind(laid.item.item_ref).spell) game.reads = laid.item.item_ref as Ref;
			else game.scrapes = true;
			toggle(game);
		} else use(game, laid.item.item_ref);
	}
	dress(game);
}
