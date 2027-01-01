import type { Game } from '../game';
import { room, type Laid } from '../grid';
import { dress, toggle } from '../menu';
import { Pack, heldOf, isItem, own, size, type Ref, type Some } from '../pack';
import { chat } from '../talk';
import type { Tally } from '../tally';
import type { Other, Table } from '../trade';
import { words } from '../words';
import { pile } from './teller';
import type { Zone } from './zone';

/** By the numbers of `ZoneTradeDoes`. */
export const DOES = { ask: 1, accept: 2, offer: 3, agree: 4, leave: 5 } as const;
/** By the numbers of `ZoneTableStands`. */
export const STANDS = { asked: 1, open: 2, done: 3, ended: 4, no_room: 5, too_new: 6, unsettled: 7 } as const;
const BARS: readonly number[] = [STANDS.no_room, STANDS.too_new, STANDS.unsettled];

/** How long one who is asked has to say yes, and how much later an ask that nothing was heard of is forgotten, in seconds. */
const [ASKS, LATER] = [20, 3];
/** The cells of either side of the table, and how many rows more the other's may have. */
const TOP = { width: 10, height: 5 };
const MOST = 10;
/** How long what changed is marked, and how long nobody can agree to it, in seconds. */
const [MARKS, HOLDS] = [3, 1];
/** How long the zone may have another offer than was made before it is taken at its word, in seconds. */
const PATIENCE = 3;
/** How long after the table is left it is told of that what was agreed to stays aside, in seconds. */
const TOLD = 0.5;

/** One line of `ZoneClient.table`, with each pile as it is written, or null for none. */
export function told(line: string): { stands: number; player: number; table: number; agreed: boolean; they: boolean; mine: string[]; theirs: string[] } | null {
	if (!line) return null;
	const [stands, player, table, agreed, they, mine, theirs] = line.split('\t');
	const all = (of = '') => of.split(';').filter(Boolean);
	return { stands: Number(stands), player: Number(player), table: Number(table), agreed: agreed === '1', they: they === '1', mine: all(mine), theirs: all(theirs) };
}

/** What `pile` has written. */
export function read(one: string): Some {
	const [ref, count, wear, print, sigil] = one.split(':');
	return { ref: ref as Ref, count: Number(count), ...(Number(wear) && { wear: Number(wear) }), ...(print && { print: Number(print) }), ...(sigil && { sigil: sigil as Ref }) };
}

const written = ({ item }: Laid): string => pile({ ref: item.item_ref as Ref, count: item.count, ...own(item) });
/** All of an offer, the same wherever on the table each lies. */
const whole = (all: readonly string[]): string => [...all].sort().join(';');
const bare = () => new Pack({ grids: { pack: { ...TOP, placed: [] } }, worn: { by_slot: {} } });

/** Lays out what the other offers, each where it lay before. Returns which are new there, and how many there is no place or row for. */
export function lays({ grid }: Pack, all: readonly string[]): { fresh: Laid[]; more: number } {
	const were = [...grid.placed];
	const kept = new Set<Laid>();
	const left = all.filter((one) => {
		const at = were.findIndex((laid) => written(laid) === one);
		if (at >= 0) kept.add(were.splice(at, 1)[0]);
		return at < 0;
	});
	grid.placed = grid.placed.filter((laid) => kept.has(laid));
	const area = ({ ref }: Some) => size(ref)[0] * size(ref)[1];
	const fresh: Laid[] = [];
	const some = left.map(read).filter(({ ref }) => isItem(ref));
	for (const one of some.sort((a, b) => area(b) - area(a))) {
		let at = room(grid, size, one.ref);
		while (!at && grid.height < MOST) {
			grid.height++;
			at = room(grid, size, one.ref);
		}
		if (at) fresh.push({ item: heldOf(one), ...at });
		if (at) grid.placed.push(fresh.at(-1)!);
	}
	return { fresh, more: left.length - fresh.length };
}

interface Open {
	player: number;
	name: string;
	with: Other & { table: Table };
	/** The table as it was last told. */
	number: number;
	theirs: string[];
	/** What the zone was last told of the player's side, what it has there, and for how long that is another. */
	said: string;
	has: string;
	differs: number;
	/** For how much longer nobody can agree, and what is new is marked. */
	holds: number;
	marks: number;
	health: number;
}

/** A trade with another player, from the asking on. What the player offers is in `pack.offered`, and theirs until a sheet has it otherwise. */
export class Barter {
	/** Whom the player asked, and who asks them, and for how much longer. */
	asked: { player: number; name: string; left: number } | null = null;
	asks: { player: number; name: string; left: number } | null = null;
	private open: Open | null = null;
	/** Whose table was left, until the zone says that it is over. */
	private left: string | null = null;
	/** For how much longer it is not told of that what was agreed to stays aside. */
	private bides = 0;
	/** Whether the last save has a deal in it. */
	private kept: boolean;
	/** The table that was settled last in it. */
	private last: number | undefined;
	/** The table that is seen. */
	private drawn = 0;

	constructor(
		private readonly game: Game,
		private readonly zone: Pick<Zone, 'trade' | 'table'>,
		private readonly send: (frame: Uint8Array) => void,
		private readonly tally: Pick<Tally, 'asides' | 'dealt' | 'settled' | 'trades' | 'hurries'>,
		/** What a player is called. */
		private readonly named: (player: number) => string | undefined,
		/** Saves the game, and returns whether that is done. */
		private readonly saves: () => boolean,
	) {
		this.kept = tally.dealt !== null;
		this.last = tally.settled.at(-1);
	}

	/** Asks someone, or says yes to them if they asked first. */
	ask(player: number, name: string): void {
		if (this.asks?.player === player) return void this.accepts();
		// What the zone says of the table that was left could not be told from its answer.
		if (this.asked || this.open || this.left !== null) return;
		this.asked = { player, name, left: ASKS + LATER };
		this.says('ask', player);
		this.game.pack.news.push(words('barter.asked', { name }));
	}

	/** Says yes to whoever asks. Returns whether anyone does. */
	accepts(): boolean {
		if (!this.asks) return false;
		this.says('accept', this.asks.player);
		return true;
	}

	/** Agrees to the table that is seen, if there is room for what is on it. */
	private agrees(): void {
		const { open } = this;
		if (!open || !open.with.table.can) return;
		if (!this.fits(open)) {
			open.with.table.notice = { text: words('barter.no_room_you'), bad: true };
			return;
		}
		if (this.drawn === open.number) {
			// Whatever becomes of this page, the next one has to know of it.
			this.tally.trades({ table: open.number, gave: open.has.split(';').filter(Boolean).map(read), got: open.theirs.map(read), name: open.name });
			this.kept = true;
			if (!this.saves()) {
				this.forgets();
				open.with.table.notice = { text: words('news.not_saved'), bad: true };
				return;
			}
		}
		this.says('agree', open.player, '', this.drawn);
	}

	/** What was agreed to is off. */
	private forgets(): void {
		this.tally.trades(null);
		this.settled();
	}

	/** Saves once more where the save lacks a trade that is settled, or has one that is off. */
	private settled(): void {
		const last = this.tally.settled.at(-1);
		if ((this.kept || last !== this.last) && !this.tally.dealt && this.saves()) [this.kept, this.last] = [false, last];
	}

	/** Whether the player has room for all that the other offers. */
	private fits({ with: { pack } }: Open): boolean {
		const mine = new Pack(structuredClone(this.game.pack.kept));
		const { hand } = this.game.pack;
		return !mine.holds([...(hand ? [hand.item] : []), ...pack.grid.placed.map(({ item }) => item)]).length;
	}

	/** Takes in what the zone has told. */
	hears(): void {
		const is = told(this.zone.table());
		if (!is) return;
		const { player, stands } = is;
		if (stands === STANDS.asked) {
			if (this.asked?.player === player) return;
			this.asked = null;
			this.asks = { player, name: this.named(player) ?? '?', left: ASKS };
		} else if (stands === STANDS.open || BARS.includes(stands)) {
			// It was left before the zone knew.
			if (this.left !== null) return;
			if (!this.open && !this.opens(player)) return;
			this.shows(is);
		} else if (stands === STANDS.done) this.done(is);
		else if (stands === STANDS.ended) this.ended(player);
	}

	/** A sheet was heard, and what was still on the table after a trade is the player's. */
	settles(): void {
		if (!this.open) this.regains();
		this.settled();
	}

	/** The line is gone. */
	parts(): void {
		const { open } = this;
		// Of what was agreed to nobody can say yet whether it came to that.
		if (open && !this.tally.dealt) this.over(open.name);
		else if (open || this.bides) this.aside(open?.name ?? this.left);
		this.bides = 0;
		this.shuts();
		this.regains();
		this.asked = this.asks = this.left = null;
	}

	/** Goes each frame, also while all else stands still. */
	run(dt: number): void {
		if (this.asked && (this.asked.left -= dt) <= 0) this.asked = null;
		if (this.asks && (this.asks.left -= dt) <= 0) this.asks = null;
		if (this.bides) this.waits(dt);
		const { game, open } = this;
		if (!open) return;
		const { life, menu, pack } = game;
		if (menu?.with !== open.with || !game.awake || life.dead !== null || game.realm.in || life.now < open.health) return this.leaves();
		open.health = life.now;
		const { table } = open.with;
		open.holds = Math.max(0, open.holds - dt);
		if (open.marks > 0 && (open.marks -= dt) <= 0) {
			table.fresh = new Set();
			if (!table.notice?.bad) table.notice = null;
		}
		const now = whole(pack.offered!.grid.placed.map(written));
		// The zone has to have heard of all the player has before they offer it.
		if (now !== open.said) this.tally.hurries();
		else if (open.has === now) open.differs = 0;
		else if ((open.differs += dt) > PATIENCE) this.yields(open);
		table.can = !table.agreed && !open.holds && now === open.said && now === open.has;
	}

	/** Tells of the offer if it is another, once all that was done before is told and nothing more is just being laid there. */
	tells(): void {
		const { open } = this;
		if (!open || this.game.menu?.lays) return;
		const now = whole(this.game.pack.offered!.grid.placed.map(written));
		if (now === open.said) return;
		[open.said, open.differs] = [now, 0];
		this.says('offer', open.player, now);
	}

	private says(does: keyof typeof DOES, player: number, items = '', table = 0): void {
		this.send(this.zone.trade(DOES[does], player, items, table));
	}

	private opens(player: number): boolean {
		const { game } = this;
		const name = this.named(player) ?? (this.asked ?? this.asks)?.name ?? '?';
		this.asked = this.asks = null;
		if (!game.awake || game.life.dead !== null || game.realm.in || this.tally.dealt) {
			this.left = name;
			this.says('leave', player);
			return false;
		}
		game.map = game.book = null;
		chat.typing = null;
		if (game.menu) toggle(game);
		game.keys.clear();
		game.aims.held = game.blocking = game.hands.holding = false;
		this.regains();
		const mine = (game.pack.offered = bare());
		const table: Table = { mine, agreed: false, they: false, can: false, fresh: new Set(), more: 0, notice: null, agrees: () => this.agrees(), seen: () => void (this.drawn = this.open?.number ?? 0), leaves: () => this.leaves() };
		this.open = { player, name, with: { pack: bare(), name, e: -1, table }, number: 0, theirs: [], said: '', has: '', differs: 0, holds: 0, marks: 0, health: game.life.now };
		toggle(game, this.open.with);
		return true;
	}

	private shows({ agreed, mine, stands, table: number, theirs, they }: NonNullable<ReturnType<typeof told>>): void {
		const open = this.open!;
		const { pack, table } = open.with;
		const { fresh, more } = lays(pack, theirs);
		const changed = whole(open.theirs) !== whole(theirs);
		if (number !== open.number || BARS.includes(stands)) {
			this.forgets();
			table.notice = null;
		}
		if (changed) {
			table.fresh = new Set(fresh);
			[open.holds, open.marks] = [HOLDS, MARKS];
			table.notice = { text: words('barter.changed', { name: open.name }), bad: false };
		}
		if (stands === STANDS.too_new) table.notice = { text: words('barter.too_new'), bad: true };
		if (stands === STANDS.unsettled) table.notice = { text: words('barter.unsettled'), bad: true };
		if (stands === STANDS.no_room) table.notice = { text: words(this.fits(open) ? 'barter.no_room' : 'barter.no_room_you'), bad: true };
		Object.assign(table, { agreed, they, more, can: false });
		[open.number, open.theirs, open.has] = [number, theirs, whole(mine)];
	}

	/** Has what the zone would not have on the table go back into the pack. */
	private yields(open: Open): void {
		const has = open.has.split(';');
		const { pack } = this.game;
		const { grid } = pack.offered!;
		const [stays, goes]: Laid[][] = [[], []];
		for (const laid of grid.placed) {
			const at = has.indexOf(written(laid));
			if (at >= 0) has.splice(at, 1);
			(at >= 0 ? stays : goes).push(laid);
		}
		grid.placed = stays;
		pack.thrown.push(...pack.holds(goes.map(({ item }) => item)));
		pack.news.push(words('news.put_right'));
		open.differs = 0;
	}

	private done({ mine, table, theirs }: { mine: string[]; table: number; theirs: string[] }): void {
		this.tally.trades({ table, gave: mine.map(read), got: theirs.map(read), name: this.open?.name ?? this.left ?? '?', done: true });
		// What is on the table stays there until the sheet comes, which has it no more.
		this.shuts();
		this.bides = 0;
		this.left = this.asked = this.asks = null;
		this.kept = true;
		this.saves();
	}

	private ended(player: number): void {
		this.forgets();
		if (this.left !== null) {
			this.over(this.left);
			this.regains();
		} else if (this.open) {
			this.over(this.open.name);
			this.shuts();
			this.regains();
		} else if (this.asked?.player === player) {
			this.game.pack.news.push(words('barter.declined', { name: this.asked.name }));
			this.asked = null;
		} else if (this.asks?.player === player) this.asks = null;
		this.left = null;
	}

	private over(name: string): void {
		this.game.pack.news.push(words('barter.ended', { name }));
	}

	/** The player goes from the table, and has back what they put there, but what they agreed to only once it is known how that ended. */
	private leaves(): void {
		const { open } = this;
		if (!open) return;
		this.left = open.name;
		this.says('leave', open.player);
		this.shuts();
		if (this.tally.dealt) this.bides = TOLD;
		else this.regains();
	}

	/** It is not known yet whether what was agreed to is still the player's. */
	private waits(dt: number): void {
		this.bides = Math.max(0, this.bides - dt);
		if (!this.bides && this.tally.dealt) this.aside(this.left);
	}

	private aside(name: string | null): void {
		this.game.pack.news.push(words('barter.aside', { name: name ?? '?' }));
	}

	/** Has back what is on no table, but what was agreed to only once a sheet tells how that ended: it may be another's. */
	private regains(): void {
		if (this.tally.dealt) return;
		this.bides = 0;
		this.game.pack.regains();
	}

	private shuts(): void {
		const { game, open } = this;
		this.open = null;
		if (!open) return;
		if (game.menu?.with === open.with) toggle(game);
		// It may have been taken back off the table before the zone knew.
		if (this.tally.asides()) dress(game);
	}
}
