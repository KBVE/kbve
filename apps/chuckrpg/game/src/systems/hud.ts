import { clocked, closed, opens } from '../closing';
import { calledHouse, readHouse } from '../doorways';
import { Vector3 } from 'three';
import { FULL, type Draw } from '../draw';
import { CELL } from '../dungeon';
import { Beast } from '../beast';
import { entry, Bulk, Enemy, Folk, Hide, Mark, Side, bulks, Struck, bodies, foes, seen, targets, type Game, type System } from '../game';
import type { Foe } from '../foe';
import { WARDS } from '../guard';
import { lasting, purges, raw, restores } from '../boons';
import { lit, offer, over, pointed, shows } from '../menu';
import { goes, landing } from '../trade';
import { PLACES, known } from '../places';
import { isSigil, lends } from '../sigil';
import { type Pack, ARROW, PHOTO, RINGS, bonus, feeds, heals, inspires, kind, nameFor, size, sigilOf, slot, tippedOf, type Ref } from '../pack';
import { closely } from '../painting';
import { npcdb, type HeldItem } from '../rows';
import { settings } from '../settings';
import { isShield } from '../shield';
import { life as lasts, whole } from '../wear';
import { Globes, own, party } from '../globes';
import { come } from '../letters';
import { SHADE, book, presses, slots } from '../bookpage';
import { pointers } from '../pointers';
import { sheet } from '../art';
import { Face, brow, opened, seenOf, type Parts, type View } from '../ui';
import { calledBy, said } from '../ally';
import { nameOf } from '../folk';
import { met } from './folk';
import { spoken } from './allies';
import { partner } from './barter';
import { putting, told } from './things';
import { SETS, trinket } from '../trinkets';
import { middle } from './beasts';
import { before, called } from './carry';
import { named } from './chart';
import { served } from './clerk';
import { at } from './fixtures';
import { rival } from '../rival';
import { rite, woken } from './necromancy';
import { hung } from './portraits';
import { grab } from './doors';
import { RISEN } from '../risen';
import { company, home } from './foes';
import { aim } from './kick';
import { spoils } from './spoils';
import type { Target } from '../target';
import { Wolf } from '../wolf';
import { kneeling } from './surface';
import { bearable, shed, spent } from './sword';
import { bare, hanging, lying } from './torch';
import { kept } from '../roster';
import { gloss, words } from '../words';
import { chat } from '../talk';
import type { Store } from '../store';
import { COSTS, SPELLS } from '../sorcery';
import { LEFT, TIPS } from '../tips';
import { called as calls } from './horses';
import { stronger } from '../potency';

/** The schools that something worn or held strengthens. */
type School = 'fire' | 'ice' | 'holy' | 'arcane' | 'shadow' | 'lightning';

/** How far off others show on the compass, and how far off one looked at is named, in metres. */
const NEAR = 14;
/** How far off allies are still shown. */
const FOLLOWS = 40;
const NAMED = 9;
/** How long a name stays once looked away from, in seconds. */
const STAYS = 1.2;
/** In how many steps what is left of a ward is shown. */
const NOTCHES = 20;
/** How far off a great hall shows, in metres. */
const HALLS = 75;
/** From how near a place of the valley is no longer on the compass, in metres. */
const HERE = 10;

/** What an item does for a while, or all at once, to be read. */
const effects = (ref: string): string[] => [
	...(restores(ref) ? [words('pack.restores')] : []),
	...(purges(ref) ? [words('pack.purges')] : []),
	...lasting(ref).map(({ of, much, long }) => words(of === 'regen' ? 'pack.regen' : of === 'sharpened' ? 'pack.sharpens' : 'pack.hardens', { much: of === 'regen' ? Math.round(much * long) : Math.round(much * 100), long })),
	...(raw(ref) ? [words('pack.raw')] : []),
];
const parts = (foe: Foe): Parts => Object.fromEntries(foe.limbs.map((l) => [l.name, l.hurt]));

type News = { text: string; left: number }[];
/** What is still to be read after `dt`. That the server does not answer is not, once it is `back`. */
export const unread = (news: News, dt: number, back: boolean): News =>
	news.map((n) => ({ ...n, left: n.left - dt })).filter((n) => n.left > 0 && !(back && n.text === words('news.only_here')));

/** Tells the player how they and those about them fare. */
export function hud(game: Game, draw: Draw): System {
	const { feet, guard, hands, life, me, pack, stage, warren } = game;
	// Each over the last. What moves with the mouse is only moved, and an open window is drawn again only when something in it is another.
	const [face, window, carried] = ['block', 'none', 'none'].map((display) => {
		const canvas = document.body.appendChild(document.createElement('canvas'));
		canvas.style.cssText = `position:fixed;left:0;top:0;z-index:1;pointer-events:none;image-rendering:pixelated;display:${display}`;
		canvas.className = 'told';
		return new Face(canvas);
	});
	let [shown, carries] = ['', ''];
	let point = { x: 0, y: 0, w: 0, h: 0 };
	const globes = new Globes();
	pointers();
	stage.over = (renderer) => globes.draw(renderer);
	let drawn = '';
	let fps: View['fps'] = null;
	let [frames, since] = [0, -1];
	let target: { of: Target; e: number; since: number } | null = null;
	const [look, to] = [new Vector3(), new Vector3()];

	/** Whoever is nearest the middle of the view, if it is on them. */
	function aimed(): number | null {
		stage.camera.getWorldDirection(look);
		let [best, least]: [number | null, number] = [null, Infinity];
		for (const e of [...bodies(game), ...targets(game).filter((e) => Struck[e] instanceof Wolf)]) {
			const { at, middle, fallen } = Struck[e] ?? Enemy[e];
			if (fallen) continue;
			to.copy(at).sub(stage.camera.position).setY(0);
			const far = to.length();
			// Anywhere from head to foot will do, so only the way round counts.
			const off = Math.abs(to.x * -look.z + to.z * look.x) / Math.hypot(look.x, look.z);
			if (far > NAMED || far > least || to.dot(look) < 0 || off > 0.35 || !seen(game, middle, true)) continue;
			[best, least] = [e, far];
		}
		return best;
	}

	/** What E and F would do to a door from here. */
	function prompts(): View['prompts'] {
		if (game.realm.in) return game.realm.prompts;
		if (game.dig.out) return game.dig.says;
		const work = game.trades.find((t) => t.out);
		if (work) return work.says;
		if (game.smith.out) return game.smith.says;
		const { mark } = aim(game);
		const out: View['prompts'] = [];
		const sword = shed(game);
		const spents = sword || hands.gathers ? [] : spent(game);
		const off = sword || hands.gathers || spents.length ? null : spoils(game);
		const dead = sword || spents.length ? null : rite(game);
		const face = sword || spents.length || off || dead?.gives ? null : hung(game);
		const piece = sword || spents.length || off || dead?.gives || face ? null : before(game);
		if (dead?.gives) out.push(['E', words('prompts.give_portrait')]);
		else if (dead && dead.fed < 1) out.push(['Q', dead.fed ? words('prompts.feed_more', { much: Math.floor(dead.fed * 100) }) : words('prompts.feed')]);
		if (face) out.push(['E', words('prompts.take_portrait')]);
		if (sword) out.push(['E', bearable(sword) ? words('prompts.take_up', { item: nameFor(sword.item.item_ref) }) : words('prompts.too_hot')]);
		if (spents.length) out.push(['E', words(spents[0].broken ? 'prompts.take_broken' : 'prompts.take_arrows', { count: spents.length })]);
		if (off) out.push(['E', words(off.foe ? 'prompts.search' : 'prompts.skin')]);
		const low = !sword && !spents.length && !off && !dead?.gives && !face && lying(game) !== null;
		const taken = sword !== null || hands.gathers || spents.length > 0 || off !== null || !!dead?.gives || face !== null || low || game.carries !== null || piece !== null;
		if (low) out.push(['E', words('prompts.take_torch')]);
		else if (game.carries) out.push(['E', words('prompts.throw')]);
		else if (piece) out.push(['E', words('prompts.take_limb', { limb: called(piece) })]);
		const torch = !taken && hanging(game) !== null;
		if (torch) out.push(['E', words('prompts.take_torch')]);
		const web = !taken && !torch && game.outside && game.web !== null;
		if (web) out.push(['E', words('prompts.take_silk')]);
		const thing = !taken && !torch && !web && game.outside && game.thing !== null ? told(game.thing) : null;
		const begins = game.trades.find((t) => t.at);
		const forge = !!begins || (!!thing && game.smith.at);
		if (begins) out.push(...begins.says);
		else if (forge) out.push(...game.smith.says);
		else if (thing) out.push(thing.ref ? ['E', words('prompts.take_thing', { item: words(thing.word) })] : ['', words(thing.word)]);
		const puts = thing && putting(game.pack, game.thing);
		if (puts) out.push(['V', words('prompts.put_thing', { item: words(trinket(SETS[puts.ref]!).word), into: words(told(puts.into).word) })]);
		const lifts = !!thing?.ref || forge;
		const ore = !taken && !torch && !web && !lifts && game.dig.at !== null;
		if (ore) out.push(...game.dig.says);
		const door = taken || torch || web || ore || lifts ? null : entry(game);
		if (door && grab(game, door)) out.push(['E', warren.swung(door) ? words('prompts.shut_door') : words('prompts.open_door')]);
		const iron = door || ore || taken || torch || game.outside ? null : at(game);
		if (iron) out.push(['E', iron.what]);
		const window = !iron && !ore && !door && !taken && !torch && served(game);
		if (window) out.push(['E', words('prompts.speak_clerk')]);
		const free = !window && !iron && !door && !taken && !torch && !web && !lifts && !ore;
		const villager = free && game.outside && !game.steed ? met(game) : null;
		const friend = free && villager === null ? spoken(game) : null;
		const ally = villager !== null || friend !== null;
		if (ally) out.push(['E', words('prompts.speak_to', { name: villager !== null ? nameOf(Folk[villager].who) : allyName(friend!) })]);
		const wild = !taken && !torch && !web && !lifts && !ore && !door && !window && !ally && game.outside ? game.wild : null;
		if (wild) out.push(['E', words('prompts.forage', { item: nameFor(wild.item) })]);
		const altar = game.outside || ore || iron || door || window || ally || taken || torch ? null : warren.ahead(feet, me.yaw, 1.9, 'altar');
		if (altar) out.push(['E', warren.burns({ altar: altar.id }) ? words('prompts.pray') : words('prompts.pray_first')]);
		const kneels = !taken && kneeling(game);
		if (kneels) out.push(['E', words('prompts.save')]);
		const trader = !taken && !torch && !web && !lifts && !ore && !wild && !door && !iron && !window && !ally && !altar && !kneels ? partner(game) : null;
		const asked = trader && game.barter!.asked;
		if (trader) out.push(asked ? ['', words('prompts.trade_waits', { name: asked.name })] : ['E', words('prompts.trade_with', { name: trader.name })]);
		if (!out.length && game.outside) {
			const { position, matrixWorld: { elements: m } } = stage.camera;
			look.set(-m[8], -m[9], -m[10]);
			const read = readHouse(position, look);
			if (read && seen(game, to.copy(position).addScaledVector(look, read.far - 0.35))) out.push(['', closed(read.at, game.hours) ? words('homes.shut', { house: calledHouse(read.at), hour: clocked(opens(read.at, game.hours)) }) : calledHouse(read.at)]);
		}
		if (!taken && !torch && !lifts && !ore && !wild && !door && !iron && !window && !ally && !trader && !altar && !kneels && game.torch.out === 1) out.push(['E', bare(game) ? words('prompts.put_up_torch') : words('prompts.throw_torch')]);
		if (mark && 'door' in mark) out.push(['F', words('prompts.kick')]);
		return out;
	}

	/** Who asks the player to trade, whatever they are at. */
	const asking = (): View['prompts'] => {
		const asks = game.realm.in ? null : game.barter?.asks;
		return asks ? [['Y', words('prompts.trade_asked', { name: asks.name })]] : [];
	};

	/** The great halls about, found again when the player has gone some way. */
	let halls: { from: { x: number; z: number }; all: ReturnType<typeof warren.halls> } | null = null;
	function lairs(): View['lairs'] {
		if (!halls || Math.hypot(halls.from.x - feet.x, halls.from.z - feet.z) > CELL * 2) halls = { from: { x: feet.x, z: feet.z }, all: warren.halls(feet, HALLS) };
		return halls.all.filter(({ id }) => !game.lairs.get(id)?.dead).map((h) => ({ dx: middle(h).x - feet.x, dz: middle(h).z - feet.z }));
	}
	const places = (): View['marks'] =>
		PLACES.filter((p) => p.far && known(p, game.found))
			.map(({ x, z, far, sign }) => ({ dx: x - feet.x, dz: z - feet.z, far, kind: sign }))
			.filter(({ dx, dz, far }) => Math.hypot(dx, dz) > HERE && Math.hypot(dx, dz) < far!)
			.map(({ dx, dz, kind }) => ({ dx, dz, kind }));
	function boss(): View['boss'] {
		const beast = targets(game).map((e) => Struck[e]).find((s) => s instanceof Beast && s.awake);
		const lord = beast ? undefined : foes(game).find((e) => rival(home(e)) && !Enemy[e].fallen && !game.entrances.has(Enemy[e]) && ((game.fray?.mind(e)?.on ?? null) !== null || !!game.host?.follows(e)));
		if (lord !== undefined) return { name: gloss(npcdb['barrow-necromancer'].name), left: Enemy[lord].left };
		return beast ? { name: gloss(npcdb[beast.kind].name), left: beast.left } : null;
	}

	/** What has been found, until it has been read: nobody reads it before they play. */
	let news: News = [];
	let parted = false;

	function menu(): View['menu'] {
		if (!game.menu) return null;
		const { hand, grid, worn } = pack;
		const [on, item] = [over(game), pointed(game)];
		const show = (i: HeldItem) => ({ ref: i.item_ref as Ref, rarity: kind(i.item_ref).rarity, count: i.count, left: whole(i) });
		const gives = (item: HeldItem, of: 'attack' | 'armor' | 'health' | 'mana') => bonus(item.item_ref, of) + lends(sigilOf(item), of);
		/** How it differs from what is worn in its place. */
		const against = (item: HeldItem) => {
			const to = slot(item.item_ref) ?? '';
			const now = to === RINGS[0] && RINGS.some((on) => !worn.by_slot[on]) ? null : worn.by_slot[to];
			if (!now || Object.values(worn.by_slot).includes(item)) return null;
			const by = (['attack', 'armor', 'health', 'mana'] as const).map((of) => [words(`pack.${of}`), gives(item, of) - gives(now, of)] as [string, number]).filter(([, much]) => much);
			const spells = stronger(item.item_ref, now.item_ref).map(([of, much]): [string, number, '%'] => [of ? words(`pack.schools.${of as School}`) : words('pack.spell_power'), much, '%']);
			return by.length || spells.length ? { name: nameFor(now.item_ref), by: [...by, ...spells] } : null;
		};
		const tell = (item: HeldItem) => {
			const { item_ref: ref } = item;
			const { name, description, rarity } = kind(ref);
			const [w, h] = size(ref);
			const does = (['attack', 'armor', 'health', 'mana'] as const).filter((b) => !isSigil(ref) && bonus(ref, b)).map((b) => words('pack.gives', { what: words(`pack.${b}`), much: bonus(ref, b) }));
			const share = (what: string, much: number) => void does.push(words('pack.gives', { what, much: `${Math.round(much * 100)}%` }));
			if (bonus(ref, 'spell_power')) share(words('pack.spell_power'), bonus(ref, 'spell_power'));
			for (const { element, magnitude } of kind(ref).affinities ?? []) share(words(`pack.schools.${element as School}`), magnitude);
			const sigil = sigilOf(item);
			const lent = sigil ?? (isSigil(ref) ? ref : undefined);
			if (sigil) does.push(words('pack.bound', { sigil: nameFor(sigil) }));
			if (lent) does.push(...(['attack', 'armor', 'mana'] as const).filter((b) => lends(lent, b)).map((b) => words('pack.gives', { what: words(`pack.${b}`), much: lends(lent, b) })));
			const on = tippedOf(item);
			if (on) does.push(words(LEFT[on.of].blade, { count: on.left }));
			const { arrows, of } = game.tipped;
			if (ref === ARROW && arrows) does.push(words(LEFT[of].arrows, { count: arrows }));
			const tip = TIPS[ref as Ref];
			if (tip) does.push(words(tip.gives));
			if (isShield(ref)) does.push(words('pack.guard', { much: WARDS[ref].much }));
			if (lasts(ref)) does.push(words('pack.condition', { much: Math.ceil(whole(item) * 100) }));
			return { of: show(item), than: against(item), name: gloss(name), description: gloss(description), rarity, size: `${w}x${h}`, does: [...does, ...(heals(ref) > 0 ? [words('pack.heals', { much: heals(ref) })] : []), ...(feeds(ref) ? [words('pack.feeds', { much: feeds(ref) })] : []), ...(inspires(ref) ? [words('pack.inspires', { much: inspires(ref) })] : []), ...effects(ref)], offer: offer(game) };
		};
		const other = game.menu.with;
		const totals = (refs: string[]): [string, string][] => (['armor', 'attack'] as const).map((of) => [of, refs.reduce((n, ref) => n + bonus(ref, of), 0)] as const).filter(([, much]) => much).map(([of, much]) => [words(`pack.${of}`), String(much)]);
		const land = typeof on !== 'object' ? null : 'cell' in on ? pack.landing(...on.cell) : 'offer' in on ? landing(pack, other!.table!.mine, ...on.offer) : 'theirs' in on && other && !other.table ? landing(pack, other.pack, ...on.theirs) : null;
		const lies = ({ grid: { placed } }: Pack) => placed.map((p) => ({ ...show(p.item), x: p.x, y: p.y, turned: p.turned }));
		const table = other?.table;
		table?.seen();
		return {
			on: lit(game),
			cells: { width: grid.width, height: grid.height },
			laid: grid.placed.map((p) => ({ ...show(p.item), x: p.x, y: p.y, turned: p.turned })),
			worn: Object.fromEntries(Object.entries(worn.by_slot).map(([s, i]) => [s, show(i)])),
			wants: hand ? (slot(hand.item.item_ref) ?? null) : null,
			goes: !hand && item && typeof on === 'object' && ('cell' in on || 'theirs' in on) ? (slot(item.item_ref) ?? null) : null,
			land: land && { x: land.x, y: land.y, size: land.size, does: land.does, on: typeof on !== 'object' ? 'mine' : 'theirs' in on ? 'theirs' : 'offer' in on ? 'offer' : 'mine' },
			called: game.called,
			other: other ? { name: other.name, sells: !!other.shop, cells: { width: other.pack.grid.width, height: other.pack.grid.height }, laid: other.pack.grid.placed.map((p) => ({ ...show(p.item), x: p.x, y: p.y, turned: p.turned, ...(table?.fresh.has(p) && { fresh: true }) })), ...(table && { table: { cells: { width: table.mine.grid.width, height: table.mine.grid.height }, laid: lies(table.mine), agreed: table.agreed, they: table.they, can: table.can, more: table.more, notice: table.notice } }), slots: (other.slots ?? []).map(({ on, name, pack: of }) => ({ at: on, name, on: of.grid.placed[0] ? show(of.grid.placed[0].item) : null, wants: !!hand && goes(hand.item.item_ref, on) })), totals: totals((other.slots ?? []).flatMap((s) => s.pack.grid.placed.map((p) => p.item.item_ref))) } : null,
			tip: item || hand ? tell(hand?.item ?? item!) : null,
			empty: typeof on === 'object' && 'slot' in on ? on.slot : typeof on === 'object' && 'tack' in on ? other!.slots![on.tack].on : null,
			photo: game.photo && (game.photo.of === PHOTO ? game.polaroids.of(game.photo.print) : closely(game.walls, game.photo.print)),
			totals: [[words('pack.armor'), String(pack.armour)], [words('pack.attack'), String(pack.attack)]],
			stores: [[words('hud.health'), life], [words('hud.mana'), game.mana], [words('hud.energy'), game.energy]].map(([name, of]) => [name, `${Math.ceil((of as Store).now)} / ${Math.round((of as Store).most)}`, (of as Store).now / (of as Store).most] as [string, string, number]),
		};
	}

	/** The pointer while a window is open, but not over a print that is held up. */
	function pointer(): View['pointer'] {
		const at = game.menu ?? game.book;
		if (!at || (game.menu && game.photo)) return null;
		const { ware } = game.menu ?? {};
		// It goes with the pointer once it is dragged off where it lies.
		const hand = game.menu && (pack.hand ?? (ware && pointed(game) !== ware.item ? ware : null));
		return {
			x: Math.round(at.x),
			y: Math.round(at.y),
			shows: game.menu ? shows(game) : presses(game) ? 'click' : 'normal',
			item: hand ? { ref: hand.item.item_ref as Ref, rarity: kind(hand.item.item_ref).rarity, count: hand.item.count, left: whole(hand.item), turned: hand.turned } : null,
			throws: !!pack.hand && !!game.menu && over(game) === 'outside',
		};
	}

	/** What one who goes with the player is called. */
	const allyName = (e: number) => (woken(e) ? words('names.thrall') : RISEN.has(Enemy[e]) ? words('names.risen') : calledBy(home(e)));

	function view(dt: number): View {
		news = [...unread(news, game.awake ? dt : 0, parted && !kept.parts), ...pack.news.splice(0).map((text) => ({ text, left: 3 }))].slice(-5);
		parted = !!kept.parts;
		const away = game.realm.in;
		const on = (game.sights = away ? null : aimed());
		if (on !== null) target = { of: Struck[on] ?? Enemy[on], e: on, since: 0 };
		else if (target && ((target.since += dt) > STAYS || (Struck[target.e] ?? Enemy[target.e]) !== target.of)) target = null;
		const all = bodies(game).filter((e) => !Enemy[e].fallen);
		const about = away ? [] : all;
		const head = away || game.outside ? null : boss();
		const shows = head && target && rival(home(target.e) ?? '') ? null : target;
		return {
			fps: settings.fps ? fps : null,
			health: life.now,
			energy: game.energy.now / game.energy.most,
			mana: game.mana.now / game.mana.most,
			rage: Math.floor(game.rage.now * NOTCHES) / NOTCHES,
			tipped: game.tipped.arrows ? game.tipped.of : null,
			most: life.most,
			wards: SPELLS.flatMap((of) => (life.wards.get(of)?.share ? [{ of, left: Math.ceil(life.wards.get(of)!.share!() * NOTCHES) / NOTCHES }] : [])),
			blood: draw.volume / FULL,
			coin: pack.count('coin'),
			spell: { of: game.spell, cost: COSTS[game.spell], can: game.mana.now >= COSTS[game.spell] && !game.rests[game.spell] && (game.spell !== 'enrage' || game.rage.full), rests: Math.ceil(game.rests[game.spell] ?? 0) },
			potion: pack.count('potion') + pack.count('vitality-potion'),
			news: [...news.map((n) => n.text), ...(kept.lacks ? [words('online.missing')] : [])],
			menu: menu(),
			book: book(game),
			pointer: pointer(),
			// In steps no finer than its pixels, as it is drawn anew for each.
			slots: away ? null : slots(game).map((s) => s && { ...s, rests: Math.ceil(s.rests * SHADE) / SHADE }),
			choosing: game.choosing > 0,
			arrows: pack.bow ? pack.count(ARROW) : null,
			drawn: game.aims.archer.phase === 'draw' ? game.aims.archer.pull : null,
			guard: guard.left < 1 || guard.broken || guard.shines ? { left: guard.left, broken: guard.broken > 0, shines: guard.shines > 0 } : null,
			yaw: me.yaw,
			north: game.north,
			near: [...about.map((e) => ({ at: Enemy[e].at, ally: Side[e] === 'ally' })), ...(away ? [] : game.minions).map(({ at }) => ({ at, ally: true })), ...(away ? [] : game.fellows).map((at) => ({ at, ally: true }))]
				.map(({ at, ally }) => ({ dx: at.x - feet.x, dz: at.z - feet.z, ally }))
				.filter((n) => Math.hypot(n.dx, n.dz) < (n.ally ? FOLLOWS : NEAR)),
			pin: away || !game.pins[game.outside ? 'valley' : 'dungeon'] ? null : (({ x, z }) => ({ dx: x - feet.x, dz: z - feet.z }))(game.pins[game.outside ? 'valley' : 'dungeon']!),
			map: game.map && named(game, game.map, stage.canvas.width, stage.canvas.height),
			marks: [...(game.outside ? places() : []), ...bulks(game).filter((e) => Mark[e] && !Hide[e]?.dead()).map((e) => ({ dx: Bulk[e].at.x - feet.x, dz: Bulk[e].at.z - feet.z, kind: Mark[e].kind, far: Mark[e].far })).filter((m) => Math.hypot(m.dx, m.dz) < m.far).map(({ dx, dz, kind }) => ({ dx, dz, kind }))],
			lairs: away || game.outside ? [] : lairs(),
			scents: away ? [] : game.scents,
			boss: head,
			horse: game.horse && { name: calls(game.horse.mood), health: game.horse.health / game.horse.most, wind: game.horse.wind },
			talk: away ? game.realm.talk : (game.trades.find((t) => t.talk)?.talk ?? game.smith.talk ?? game.altar.talk ?? game.desk.talk ?? game.speaks.talk),
			work: away ? null : (game.trades.find((t) => t.gauge)?.gauge ?? game.smith.work),
			allies: [
				...company(game).filter((e) => !Enemy[e].fallen).map((e) => ({ id: home(e), name: allyName(e), left: Enemy[e].left, parts: parts(Enemy[e]) })),
				...game.hounds.filter(({ hound }) => !hound.fallen).map(({ e, hound }) => ({ id: `hound ${e}`, name: words('names.risen_wolf'), left: hound.left, parts: {} })),
				// In sixtieths, as all that is written is drawn anew for each.
				...(game.golem ? [{ id: 'golem', name: words('names.golem'), left: game.golem.left(), parts: {}, stays: Math.ceil(game.golem.stays() * 60) / 60 }] : []),
			],
			target: shows && { name: Side[shows.e] === 'ally' ? allyName(shows.e) : (game.hunts.of(warren.seed, home(shows.e))?.name ?? gloss(npcdb[rival(home(shows.e) ?? '') ? 'barrow-necromancer' : shows.of.kind].name)), ally: Side[shows.e] === 'ally', parts: shows.of instanceof Wolf ? null : parts(shows.of as Foe), left: shows.of.left },
			prompts: [...prompts(), ...asking()],
			dead: life.dead !== null,
			chat: chat.shown(),
			rest: game.awake ? null : { screen: game.rest.screen, on: game.rest.on, side: game.rest.side },
		};
	}

	return (dt, time) => {
		if (since < 0) since = time;
		else frames++;
		// Counted by the clock, since `dt` is cut short when a frame is slow.
		if (time - since >= 0.5) [fps, frames, since] = [Math.round(frames / (time - since)), 0, time];
		game.choosing = Math.max(0, game.choosing - dt);
		const now = view(dt);
		const { width, height, style } = stage.canvas;
		game.brow = brow(width, now.boss !== null);
		globes.size.set(width, height);
		globes.all = now.dead || now.rest || now.map ? [] : [...own(now, width), ...party(now, width)];
		// Drawing it costs more than finding out that it would look the same.
		// Its pictures come in after it is opened.
		const as = `${come} ${style.width} ${style.height} ${!!sheet()} ${width} ${height}`;
		const looks = (of: unknown) => `${as} ${JSON.stringify(of, (_, v) => (typeof v === 'number' ? Math.round(v * 200) / 200 : v))}`;
		const look = looks(seenOf(now));
		if (look !== drawn) {
			drawn = look;
			[face.canvas.style.width, face.canvas.style.height] = [style.width, style.height];
			face.draw(now, width, height);
		}
		const open = opened(now);
		const opens = open ? looks(open) : '';
		if (opens !== shown) {
			shown = opens;
			if (open) {
				[window.canvas.style.width, window.canvas.style.height] = [style.width, style.height];
				window.window(now, width, height);
			}
			window.canvas.style.display = open ? 'block' : 'none';
		}
		const held = open && now.pointer;
		const holds = held ? looks([held.item, held.shows, held.throws, !!pointers()]) : '';
		const scale = parseFloat(style.width) / width;
		if (holds !== carries) {
			carries = holds;
			if (held) {
				point = carried.carried(held);
				[carried.canvas.style.width, carried.canvas.style.height] = [`${point.w * scale}px`, `${point.h * scale}px`];
			}
			carried.canvas.style.display = held ? 'block' : 'none';
		}
		if (held) carried.canvas.style.transform = `translate(${(held.x - point.x) * scale}px,${(held.y - point.y) * scale}px)`;
	};
}
