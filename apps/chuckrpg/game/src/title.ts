import { credits } from './credits';
import { onceDrawn } from './art';
import { id, join, joining, leaving, offered, part, refused, returned, who } from './account';
import type { OAuthProvider } from '@kbve/astro/auth/providers';
import { SPAN } from './dungeon';
import { file } from './files';
import { Pack } from './pack';
import { cursor } from './pointers';
import { belongs, LONGEST, madeAt, named, owned, read, SLOTS, write, type Save } from './save';
import { erases, heard, kept, sends, sync } from './roster';
import { controls, Picker, spot, type Screen } from './screens';
import { change, preferences, settings } from './settings';
import { floorOf } from './stairs';
import { chat } from './talk';
import { tally } from './tally';
import { Face } from './ui';
import RELEASE from '../version.toml?raw';
import { words } from './words';

/** How long ago something was, in words. */
export function ago(ms: number): string {
	const minutes = Math.floor(ms / 60000);
	if (minutes < 1) return words('title.now');
	if (minutes < 60) return words('title.minutes', { count: minutes });
	const hours = Math.floor(minutes / 60);
	return hours < 24 ? words('title.hours', { count: hours }) : words('title.days', { count: Math.floor(hours / 24) });
}

/** Where the game that is played was last saved, and how long ago; `safe` is whether all that was done is on the zone's disk. */
export function stands({ here, there, ended, line, stale }: Pick<typeof kept, 'here' | 'there' | 'ended' | 'line' | 'stale'> = kept, now = Date.now(), safe = !tally.owes().length): string | undefined {
	if (ended) return words('screens.ended');
	if (stale) return words('screens.outdated');
	if (line === false) return words('screens.kept_here');
	if (here === null) return undefined;
	return there !== null && there >= here && (line === null || safe) ? words('screens.saved_account', { ago: ago(now - there) }) : words('screens.saved_here', { ago: ago(now - here) });
}

/** What is told of a save before it is gone on from, a line each. */
export function tells(save: Save, now: number): string[] {
	const where = save.fresh || save.outside?.at ? words('floors.valley') : words(floorOf(Math.floor(save.at.x / SPAN)).name);
	const what = save.fresh ? [words('title.begun')] : [words('title.coins', { count: new Pack(structuredClone(save.kept)).count('coin') }), words('title.allies', { count: save.allies.length })];
	return [where, what.join(', '), ...(save.when ? [ago(now - save.when)] : [])];
}
export const told = (save: Save, now: number) => tells(save, now).join(', ');
/** What the player of a save wears, by its slot. */
const worn = ({ kept }: Save) => Object.fromEntries(Object.entries(kept.worn?.by_slot ?? {}).map(([on, item]) => [on, item.item_ref]));

/** The release this page is of, which is its zone's. */
const version = /^version = "(.+)"/m.exec(RELEASE)?.[1] ?? '';
/** What the chat is doing, as the title tells it. */
const chatting = { on: () => words('chat.on'), opening: () => words('chat.opening'), off: () => words('chat.off') };

/** The first screen; `name` is who is signed in, null for nobody, undefined while that is not yet known, and absent where there is no signing in. */
export const home = (account?: { name: string | null | undefined }, talk = chat.state): Screen => ({
	heading: 'ChuckRPG',
	foot: [`v${version}`, ...(account ? [chatting[talk]()] : [])].join('  ·  '),
	note: account?.name ? words('account.as', { name: account.name }) : account?.name === null ? words('account.online') : undefined,
	home: true,
	rows: [
		account && !account.name ? { does: 'account', name: words('account.either') } : { does: 'games', name: words('title.play') },
		{ does: 'settings', name: words('screens.settings') },
		...(account?.name ? [{ does: 'part', name: words('account.part') }] : []),
	],
});

const nameOf = (save: Save, slot: number) => named(save.name) ?? words('title.save', { slot: slot + 1 });

/** Where one is named, with what is typed so far: a new one before it is begun, or one there is. */
export const naming = (slot: number, typed: string, anew: boolean): Screen => ({
	heading: words('title.naming'),
	note: words('title.naming_note'),
	rows: [{ does: 'typed', name: words('title.name'), value: `${typed}_` }, { does: `${anew ? 'begin' : 'called'} ${slot}`, name: words(anew ? 'title.begin' : 'title.keep') }, { does: anew ? 'cards' : `change ${slot}`, name: words('screens.back') }],
	back: anew ? 'cards' : `change ${slot}`,
});

/** What can be done with one besides playing it. */
export const changing = (slot: number, save: Save): Screen => ({
	heading: nameOf(save, slot),
	rows: [{ does: `rename ${slot}`, name: words('title.rename') }, { does: `erase ${slot}`, name: words('title.erase') }, { does: 'cards', name: words('screens.back') }],
	back: 'cards',
});

/** The characters there are to go on with, and the room there is for new ones. */
export const games = (saves: (Save | null)[], now: number, note?: string): Screen => ({
	heading: words('title.choose'),
	note,
	rows: [
		...saves.map((save, i) => (save ? { does: `play ${i}`, name: nameOf(save, i), card: { tells: tells(save, now), worn: worn(save) }, side: { does: `change ${i}`, name: words('title.change') } } : { does: `play ${i}`, name: words('title.new'), card: { tells: [words('title.empty', { slot: i + 1 })], worn: {} } })),
		{ does: 'back', name: words('screens.back') },
	],
	back: 'back',
});

/** While an account's characters are fetched. */
export const fetching = (): Screen => ({ heading: words('title.fetching'), rows: [{ does: 'back', name: words('screens.back') }], back: 'back' });
export const unreached = (): Screen => ({
	heading: words('title.unreached'),
	rows: [{ does: 'games', name: words('title.again') }, { does: 'guest', name: words('account.guest') }, { does: 'back', name: words('screens.back') }],
	back: 'back',
});

export const erasing = (slot: number, save: Save, now: number): Screen => ({
	heading: words('title.erase_ask', { name: nameOf(save, slot) }),
	note: words('title.erase_note', { save: told(save, now) }),
	rows: [{ does: 'cards', name: words('title.erase_no') }, { does: `gone ${slot}`, name: words('title.erase_yes') }],
	back: 'cards',
});

/** A game that can be gone on with. Without a save it is a new one, for any slot that is empty. */
export interface Going {
	slot: number | null;
	save: Save | null;
}

/** The slot last played, or the one given. */
export function likely(saves: (Save | null)[], asked: number | null = null): Going {
	if (asked !== null && asked in saves) return { slot: asked, save: saves[asked] };
	const slot = saves.reduce((best, s, i) => (s && (best < 0 || (s.when ?? 0) > (saves[best]!.when ?? 0)) ? i : best), -1);
	return slot < 0 ? { slot: null, save: null } : { slot, save: saves[slot] };
}

/** A save by another name, or by none. It is still of when it was played. */
export function renamed({ name: _, ...save }: Save, name: string | undefined, when: number): Save {
	return { ...save, ...(name && { name }), when, played: madeAt(save) };
}

/** Whether a game that was made for `going` is the one for a slot with that in it. */
export const suits = (going: Going, slot: number, save: Save | null): boolean => (going.save ? going.slot === slot && save?.when === going.save.when && save?.seed === going.save.seed : !save);

const all = () => Array.from({ length: SLOTS }, (_, i) => read(i));

const FADES = 900;
/** Whether whoever plays has a dungeon of their own. */
const apart = () => owned() === null && settings.alone;

/** The title over the stage, in use while the game behind it is made. */
export class Title {
	/** The game to make meanwhile. If another is chosen the page is loaded anew for that one, as nothing that is made can be unmade. */
	readonly going: Going;
	/** The slot that was chosen, once the game for it is ready too. */
	readonly chosen: Promise<number>;
	/** Stands for the valley until that can be drawn. */
	private readonly still = document.body.appendChild(document.createElement('div'));
	private readonly canvas = document.body.appendChild(document.createElement('canvas'));
	private readonly face = new Face(this.canvas);
	private readonly ends = new AbortController();
	private readonly picker: Picker;
	private go!: (slot: number) => void;
	/** The slot that is waited for. */
	private waits: number | null = null;
	private made = false;
	/** Whose characters there were as the game began to be made, and whether they play alone. */
	private readonly by = { of: owned(), apart: apart() };
	/** Where the pointer is over the picture, -1 to 1 each way from its middle. */
	readonly lean = { x: 0, y: 0 };
	/** What a new character is called, if anything. */
	called?: string;
	/** What a name is typed in, unseen: only a field of the page's own takes every keyboard there is. */
	private field: HTMLInputElement | null = null;
	private share = 0;
	/** Who is signed in, or null for nobody, once that is known. */
	private name?: string | null;

	constructor(private readonly stage: HTMLCanvasElement) {
		const { slot: asked = null, called } = (history.state ?? {}) as { slot?: number; called?: string };
		this.called = called;
		history.replaceState(null, '');
		this.going = likely(all(), asked);
		this.picker = new Picker(asked === null ? this.home : this.loading);
		this.waits = asked;
		this.chosen = new Promise((go) => (this.go = go));
		const { canvas, ends, picker } = this;
		canvas.style.cssText = 'position:fixed;left:0;top:0;z-index:2;image-rendering:pixelated';
		this.still.style.cssText = `position:fixed;left:0;top:0;z-index:1;image-rendering:pixelated;background:#000 url(${file('title.webp')}) center/cover;transition:opacity ${FADES}ms`;
		document.body.dataset.titled = '';
		const { signal } = ends;
		addEventListener('keydown', (e) => {
			if (this.field && (e.isComposing || !/^(ArrowUp|ArrowDown|Enter|NumpadEnter|Escape)$/.test(e.code))) return;
			if (/^(Arrow|Tab|Space)/.test(e.code)) e.preventDefault();
			if (!e.repeat) this.does(picker.key(e.code));
		}, { signal });
		addEventListener('mousemove', (e) => {
			[this.lean.x, this.lean.y] = [(e.clientX / innerWidth) * 2 - 1, (e.clientY / innerHeight) * 2 - 1];
			canvas.style.cursor = cursor(picker.point(...spot(e, stage)) ? 'click' : 'normal');
			this.draw();
		}, { signal });
		canvas.addEventListener('mousedown', (e) => {
			// Or the field would no longer be typed in.
			if (this.field) e.preventDefault();
			if (e.button === 0) this.does(picker.click(...spot(e, stage)));
		}, { signal });
		addEventListener('resize', () => this.draw(), { signal });
		document.fonts.addEventListener('loadingdone', () => this.draw(), { signal });
		for (const bad of ['error', 'unhandledrejection']) addEventListener(bad, () => this.broke(), { signal });
		chat.changed = () => {
			if (!picker.screen.home) return;
			picker.show(this.home, picker.on);
			this.draw();
		};
		onceDrawn(() => ends.signal.aborted || this.draw());
		if (offered()) {
			if (refused()) {
				picker.show(joining(words('account.failed')));
				// Or it would be told again each time the page is loaded.
				history.replaceState(null, '', location.pathname);
			}
			void this.meet();
		}
		this.draw();
	}

	private get home(): Screen {
		const { name } = this;
		return home(offered() ? { name } : undefined);
	}

	/** Finds out who is signed in. Whatever goes wrong with that, the game can be played. */
	private async meet(): Promise<void> {
		const back = returned();
		const shown = this.picker.screen;
		this.name = await who().catch(() => null);
		if (this.ends.signal.aborted) return;
		if (this.name) chat.start();
		const { screen } = this.picker;
		// Whoever was signed in all along has nothing to choose there.
		const asks = this.name && screen.rows.some(({ does }) => does.startsWith('join'));
		if (screen !== shown && !asks) return;
		if (this.name && (asks || (shown.home && back))) this.does('games');
		else if (shown.home) this.picker.show(this.home, this.picker.on);
		this.draw();
	}

	private async join(by: OAuthProvider): Promise<void> {
		const going = leaving(by);
		this.picker.show(going);
		await join(by).catch(() => {
			if (this.picker.screen !== going) return;
			this.picker.show(joining(words('account.failed')));
			this.draw();
		});
	}

	/** Shows the characters of whoever is signed in, once they are as the server has them, or a guest's. */
	private async choose(): Promise<void> {
		const { picker } = this;
		const show = (note?: string) => picker.show(games(all(), Date.now(), note), likely(all()).slot ?? 0);
		if (!this.name || !id) {
			belongs(null);
			return show();
		}
		belongs(id);
		const waits = fetching();
		picker.show(waits);
		const reached = await sync().then(() => true, () => false);
		if (picker.screen !== waits || this.ends.signal.aborted) return;
		if (reached || heard()) show(reached ? undefined : words('title.later'));
		else picker.show(unreached());
		this.draw();
	}

	/** Asks what one is called. */
	private asks(slot: number): void {
		const had = read(slot);
		const field = (this.field = document.body.appendChild(document.createElement('input')));
		field.maxLength = LONGEST * 2;
		field.value = named(had?.name) ?? '';
		field.style.cssText = 'position:fixed;left:50%;top:50%;width:1px;height:1px;padding:0;border:0;opacity:0;font-size:16px';
		const show = (on: number) => this.picker.show(naming(slot, [...field.value].slice(0, LONGEST).join(''), !had), on);
		field.addEventListener('input', () => {
			show(this.picker.on);
			this.draw();
		});
		show(1);
		field.focus();
	}

	private rename(slot: number, name: string | undefined): void {
		const save = read(slot)!;
		const { going } = this;
		// What was made for it is still the game for it.
		const same = going.slot === slot && going.save?.when === save.when;
		const now = renamed(save, name, Date.now());
		if (!write(now, slot)) return;
		if (same) Object.assign(going.save!, { when: now.when, played: now.played });
		sends(slot);
	}

	private async part(): Promise<void> {
		this.name = null;
		chat.stop();
		this.picker.show(this.home);
		await part().catch(() => {});
	}

	private get loading(): Screen {
		return { heading: words('title.loading'), rows: [], share: this.share };
	}

	private draw(): void {
		const { canvas, stage, still } = this;
		for (const { style } of [canvas, still]) [style.width, style.height] = [stage.style.width, stage.style.height];
		this.face.screen(this.picker, stage.width, stage.height, true);
	}

	private does(what: string | null): void {
		const { picker } = this;
		const [verb, name, by] = (what ?? '').split(' ');
		const slot = Number(name);
		if (!verb || verb === 'typed') return this.draw();
		const typed = named(this.field?.value);
		this.field?.remove();
		this.field = null;
		if (verb === 'back') picker.show(this.home);
		if (verb === 'games') void this.choose();
		if (verb === 'guest') belongs(null);
		if (verb === 'guest' || verb === 'cards') picker.show(games(all(), Date.now()), likely(all()).slot ?? 0);
		if (verb === 'settings') picker.show(preferences(settings, !!this.name));
		if (verb === 'controls') picker.show(controls());
		if (verb === 'credits') picker.show(credits());
		if (verb === 'set') {
			change(name, Number(by ?? 1));
			picker.show(preferences(settings, !!this.name), picker.on);
		}
		if (verb === 'erase') picker.show(erasing(slot, read(slot)!, Date.now()));
		if (verb === 'gone') {
			erases(slot);
			picker.show(games(all(), Date.now()), slot);
		}
		if (verb === 'account') picker.show(joining());
		if (verb === 'join') void this.join(name as OAuthProvider);
		if (verb === 'part') void this.part();
		if (verb === 'again') location.reload();
		if (verb === 'change') picker.show(changing(slot, read(slot)!));
		if (verb === 'rename') this.asks(slot);
		if (verb === 'called') {
			this.rename(slot, typed);
			picker.show(games(all(), Date.now()), slot);
		}
		if (verb === 'begin') this.called = typed;
		if (verb === 'play' && !read(slot)) this.asks(slot);
		else if (/^(play|begin|go)$/.test(verb)) this.play(slot);
		this.draw();
	}

	/** The pointer is asked for at once, as it may be only just after a click. */
	private play(slot: number): void {
		this.canvas.style.cursor = '';
		this.picker.show(this.loading);
		if (!suits(this.going, slot, read(slot)) || (this.by.of !== owned() && this.by.apart !== apart())) {
			history.replaceState({ slot, called: this.called }, '');
			return location.reload();
		}
		hold(this.stage);
		if (this.made) this.go(slot);
		else this.waits = slot;
	}

	/** Has it known how much of the game is made. */
	at(share: number): void {
		this.share = share;
		if (this.picker.screen.share === undefined) return;
		this.picker.show(this.loading);
		this.draw();
	}

	/** The game is there. A page that was loaded for it has to be touched once more before it may have the pointer. */
	ready(): void {
		this.made = true;
		if (this.waits === null) return;
		if (document.pointerLockElement || navigator.userActivation?.isActive) return this.go(this.waits);
		this.picker.show({ heading: words('title.ready'), rows: [{ does: `go ${this.waits}`, name: words('title.begin') }, { does: 'back', name: words('screens.back') }], back: 'back' });
		this.draw();
	}

	/** The stage has the valley on it, which is seen from here on. */
	lives(): void {
		this.still.style.opacity = '0';
	}

	/** Something went wrong. Once the game is made that is its own affair. */
	private broke(): void {
		if (this.made) return;
		this.picker.show({ heading: words('title.failed'), rows: [{ does: 'again', name: words('title.again') }] });
		this.draw();
	}

	close(): void {
		chat.changed = () => {};
		this.ends.abort();
		this.field?.remove();
		this.canvas.remove();
		this.still.remove();
		delete document.body.dataset.titled;
	}
}

/** Asks for the pointer. A browser may refuse, above all just after it was let go of. */
export function hold(canvas: HTMLCanvasElement): void {
	(canvas.requestPointerLock() as Promise<void> | undefined)?.catch?.(() => {});
}
