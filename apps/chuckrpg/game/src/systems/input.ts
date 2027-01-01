import { choose, glide, leafs, press } from '../bookpage';
import { credits } from '../credits';
import { STRINGS } from '../kite';
import { nearer, pan } from '../map';
import { moved } from '../mouse';
import { act, click, drop, drink, halve, lay, point, takeAll, toggle } from '../menu';
import { cursor } from '../pointers';
import { FOV } from '../stage';
import { entry, type Game } from '../game';
import { chooses, held, kept, pends, sent, sync, type autosave } from '../roster';
import { controls, halted, leaving, parted, parting, paused, spot, type Screen } from '../screens';
import { change, preferences, settings, turns } from '../settings';
import { saddlebag, tack } from '../saddle';
import { hold, stands } from '../title';
import { words } from '../words';
import { part } from '../account';
import { chat } from '../talk';
import { SHOWS, Wheel, step } from '../quick';
import { met } from './folk';
import { spoken } from './allies';
import { proposes } from './barter';
import { told } from './things';
import { before } from './carry';
import { served } from './clerk';
import { at } from './fixtures';
import { rite } from './necromancy';
import { hung } from './portraits';
import { spoils } from './spoils';
import { kneeling } from './surface';
import { shed, spent } from './sword';
import { hanging, lying } from './torch';
import { pin } from './chart';
import { beside, keyed } from '../tabs';
import { at as opened, visit } from './visit';
import { called } from './horses';

/** How far up and down the player can look, in radians. The view's lower edge stops at the belt: further down, the body is seen to end. */
const UP = 1.4;
export const DOWN = (FOV * Math.PI) / 360 - 1.663;

/** How long it is until the second of a pile is laid while the button is down, and at least between two, in milliseconds, and how much sooner each comes than the last. */
const LAYS = { first: 400, least: 40, sooner: 0.8 };

/** Keys and mouse, as they come in. */
export function input(game: Game, saving: ReturnType<typeof autosave>): void {
	const { aims, hands, feet, keys, me, warren } = game;
	const { canvas } = game.stage;
	/** Keys while the pack is open; everything else waits until it is shut. */
	const browse = (code: string) => {
		if (code === 'KeyY') game.menu?.with?.table?.agrees();
		if (code === 'KeyR') game.pack.turn();
		if (code === 'KeyT') game.pack.tidy();
		if (code === 'KeyE') act(game);
		if (code === 'KeyH') drink(game);
		if (code === 'Space') takeAll(game);
	};
	/** Lets go of all that was held, as a page is opened over it. */
	const stills = () => {
		keys.clear();
		aims.held = game.blocking = hands.holding = false;
	};
	const waits = () => paused(undefined, stands(), kept.stale || kept.lacks);
	/** Saves, and has a screen take the player out of the game. */
	const breaks = (screen: Screen) => {
		saving.now();
		chat.typing = null;
		game.map = game.book = null;
		game.awake = false;
		stills();
		document.exitPointerLock();
		game.rest.show(screen);
	};
	let stopped = false;
	/** Whether a screen is there that says why the game stands still, and whether it was played before that, with the pointer or without. */
	let stood: { awake: boolean; held: boolean } | null = null;
	/** Has the player told once it takes longer than a moment, and go on where they were when it is over. */
	const parts = () => {
		const { parts: why } = kept;
		if (why === 'blink') {
			saving.now();
			return stills();
		}
		if (why) {
			if (!stood) {
				stood = { awake: game.awake, held: document.pointerLockElement === canvas };
				saving.now();
				chat.typing = null;
				game.map = game.book = null;
				game.awake = false;
				stills();
			}
			return game.rest.show(parted(why));
		}
		if (!stood) return;
		// Whoever has let go of the pointer meanwhile takes it again by a click.
		game.awake = stood.awake && (!stood.held || document.pointerLockElement === canvas);
		stood = null;
		if (!game.awake) game.rest.show(waits());
	};
	let was: typeof kept.parts = null;
	kept.changed = () => {
		if (kept.halted) {
			game.menu = null;
			if (!stopped) breaks(halted(kept.halted));
			stopped = true;
			return;
		}
		if (kept.parts !== was) {
			was = kept.parts;
			return parts();
		}
		if (!game.awake && game.rest.screen.rows[0]?.does === 'resume') game.rest.show(waits(), game.rest.on);
	};
	document.addEventListener('visibilitychange', () => document.hidden && saving.now());
	addEventListener('pagehide', saving.now);
	/** What has been chosen while nobody plays. */
	const rest = (what: string | null) => {
		if (what === 'controls') game.rest.show(controls());
		if (what === 'credits') game.rest.show(credits());
		if (what === 'settings') game.rest.show(preferences(settings, held(game)));
		const [verb, name, by] = (what ?? '').split(' ');
		if (verb === 'set') {
			change(name, Number(by ?? 1));
			game.rest.show(preferences(settings, held(game)), game.rest.on);
		}
		if (what === 'leave') game.rest.show(leaving());
		if (what === 'back') game.rest.show(stood && was && was !== 'blink' ? parted(was) : waits());
		if (what === 'part' && held(game)) {
			// The character is the account's, and is not played without it.
			chat.stop();
			saving.now();
			game.rest.show(parting());
			void sent().then(part).catch(() => {}).then(() => location.reload());
		} else if (what === 'part') {
			chat.stop();
			void part().catch(() => {});
			game.rest.show(waits());
		}
		// A new page is the one sure way to have nothing left of the game.
		if (what === 'quit') {
			game.rest.show(parting());
			void sent().then(() => location.reload());
		}
		if (what === 'again') {
			saving.now();
			game.rest.show(parting());
			void sent().then(() => {
				history.replaceState({ slot: game.slot }, '');
				location.reload();
			});
		}
		if (what === 'here') {
			game.rest.show({ heading: words('title.fetching'), rows: [] });
			void sync().then(
				() => {
					history.replaceState({ slot: game.slot }, '');
					location.reload();
				},
				() => game.rest.show(halted(kept.halted!, words('title.unreached'))),
			);
		}
		if (what === 'mine' || what === 'theirs') {
			game.rest.show({ heading: words('title.fetching'), rows: [] });
			void chooses(what === 'mine').then(kept.again, () => game.rest.show(halted('both', words('title.unreached'))));
		}
		if (what === 'resume') {
			game.awake = true;
			hold(canvas);
		}
	};
	addEventListener('keydown', (e) => {
		if (game.awake && pends()) return void (/^(Arrow|Tab|Space)/.test(e.code) && e.preventDefault());
		if (!game.awake) {
			if (/^(Arrow|Tab|Space)/.test(e.code)) e.preventDefault();
			return void (e.repeat || rest(game.rest.key(e.code)));
		}
		if (chat.typing !== null) {
			if (!e.repeat || e.code === 'Backspace') chat.key(e);
			return e.preventDefault();
		}
		if (e.code === 'Escape') return void (e.repeat || stop());
		if ((e.code === 'Enter' || e.code === 'NumpadEnter') && !e.repeat && !game.menu && !game.book) {
			keys.clear();
			game.blocking = hands.holding = false;
			return void (chat.typing = '');
		}
		const page = opened(game);
		// A saddlebag, a shop or what the dead had is no page: a pack is one only while it is open by itself.
		const to = keyed(e.code) ?? (page && !game.menu?.with ? beside(page, e.code) : null);
		if (to && (page || to !== 'pack')) {
			e.preventDefault();
			if (e.repeat || game.realm.in || game.life.dead !== null) return;
			visit(game, to);
			return stills();
		}
		if (game.book || game.map) {
			e.preventDefault();
			if (e.repeat) return;
			if (game.book) leafs(game, e.code);
			else if (/^(Tab|KeyE)$/.test(e.code)) game.map = null;
			return stills();
		}
		if (e.code === 'Tab' || e.code === 'KeyI') {
			e.preventDefault();
			if (e.repeat || game.life.dead !== null || game.realm.in) return;
			const { saddle } = game;
			const slots = saddle ? [{ on: 'saddle' as const, name: words('pack.slots.saddle'), pack: tack(game.pack.kept, saddle.horse, 'saddle') }] : [];
			toggle(game, saddle && !game.menu ? { pack: saddlebag(game.pack.kept, saddle.horse), name: called(saddle.mood), e: saddle.e, slots } : undefined);
			keys.clear();
			game.blocking = hands.holding = false;
			return;
		}
		if (game.menu) return void (e.repeat || browse(e.code));
		if (e.code === 'KeyY' && !e.repeat && !game.realm.in && game.barter?.accepts()) return;
		keys.add(e.code);
		if (game.realm.in) {
			if (e.code === 'Space') {
				e.preventDefault();
				if (!e.repeat) feet.jump();
			}
			if (e.repeat) return;
			if (e.code === 'KeyE') game.realm.asks = true;
			if (/^Digit[1-9]$/.test(e.code)) game.realm.answers = Number(e.code[5]);
			return;
		}
		if (e.code === 'KeyZ' && !e.repeat) game.dodges = true;
		if (game.rolls) return void (e.code === 'Space' && e.preventDefault());
		const { outside } = game;
		const work = game.trades.find((t) => t.out);
		const talks = game.trades.find((t) => t.talk) ?? (game.smith.talk ? game.smith : game.altar.talk ? game.altar : game.desk.talk ? game.desk : game.speaks);
		if (talks.talk && !e.repeat) {
			if (/^Digit[1-9]$/.test(e.code)) talks.answers = Number(e.code[5]);
			if (e.code === 'KeyE') return void (talks.asks = true);
		}
		else if (!e.repeat && hands.move?.name !== 'cast' && /^Digit[1-9]$/.test(e.code)) choose(game, Number(e.code[5]) - 1);
		if (e.code === 'KeyQ' && !e.repeat) {
			hands.holding = true;
			hands.start('cast');
		}
		// Getting on and off goes before all else E does, whatever the hands are at.
		if (e.code === 'KeyE' && !e.repeat && (game.rides || (outside && game.steed && spoken(game) === null))) game.mounts = true;
		else if (e.code === 'KeyE' && !e.repeat && game.dig.out) game.dig.asks = true;
		else if (e.code === 'KeyE' && !e.repeat && work) work.asks = true;
		else if (e.code === 'KeyE' && !e.repeat && game.smith.out) game.smith.asks = true;
		else if (e.code === 'KeyE' && !e.repeat && !hands.works) {
			// One press does one thing.
			if (shed(game) || spent(game).length || spoils(game) || rite(game)?.gives || hung(game)) game.regains = true;
			else if (lying(game)) game.torch.asked = true;
			else if (game.carries || before(game)) game.takes = true;
			else if (kneeling(game)) game.kneels = true;
			else if (outside && game.web !== null) game.tears = true;
			else if (outside && game.thing !== null && told(game.thing).ref) game.lifts = true;
			else if (game.dig.at !== null) game.dig.asks = true;
			else if (game.trades.some((t) => t.at)) game.trades.find((t) => t.at)!.asks = true;
			else if (outside && game.smith.at) game.smith.asks = true;
			else if (outside && (game.asked = entry(game))) return;
			else if (outside && met(game) !== null) game.desk.asks = true;
			else if (outside && spoken(game) !== null) game.speaks.asks = true;
			else if (outside && game.wild) game.picks = true;
			else if (outside && proposes(game)) return;
			else if (outside || hanging(game)) game.torch.asked = true;
			else if ((game.asked = entry(game))) return;
			else if ((game.works = at(game))) return;
			else if (served(game)) game.desk.asks = true;
			else if (spoken(game) !== null) game.speaks.asks = true;
			else if (!(game.prays = warren.ahead(feet, me.yaw, 1.9, 'altar')) && !proposes(game)) game.torch.asked = true;
		}
		if (e.code === 'KeyF' && !e.repeat && (!outside || entry(game))) game.kick = true;
		if (e.code === 'KeyT' && !e.repeat) {
			// Out of a shield it has to be taken.
			const no = game.pack.shield && game.pack.torch ? void (game.torch.stows = true) : game.pack.douse();
			if (no) game.pack.news.push(no);
		}
		if (e.code === 'KeyH' && !e.repeat) drink(game);
		if (e.code === 'KeyR' && !e.repeat) work ? (work.turns = true) : game.smith.out ? (game.smith.heats = true) : (game.swaps = true);
		if (e.code === 'KeyX' && !e.repeat && game.pack.sword) game.sheathes = hands.armed ? 'put' : 'draw';
		if (e.code === 'KeyC' && !e.repeat) game.walks = !game.walks;
		if (e.code === 'KeyV' && !e.repeat && outside && game.thing !== null) game.puts = true;
		if (e.code === 'Space') {
			e.preventDefault();
			if (!e.repeat && !game.rides) feet.jump();
		}
	});
	addEventListener('keyup', (e) => {
		keys.delete(e.code);
		if (e.code === 'KeyQ') hands.holding = false;
	});
	/** Nobody plays until they say so. Only Escape asks for it: who looks away plays on. */
	const stop = () => {
		chat.typing = null;
		game.map = game.book = null;
		if (game.awake) {
			saving.now();
			game.rest.show(waits());
		}
		game.awake = false;
	};
	/** Where the pointer was when the button that is still down lifted something. */
	let lifted: { x: number; y: number } | null = null;
	let laying: ReturnType<typeof setTimeout> | undefined;
	const rests = () => {
		clearTimeout(laying);
		if (game.menu) game.menu.lays = false;
	};
	/** Lays one out of the hand, and another after a while for as long as the button is down, sooner each time. */
	const layer = (menu: NonNullable<Game['menu']>, wait = LAYS.first) => {
		if (game.menu !== menu || !game.pack.hand) return rests();
		menu.lays = lay(game);
		laying = setTimeout(layer, wait, menu, Math.max(LAYS.least, wait * LAYS.sooner));
	};
	/** Forgets what the button is down on, as its release may be told to another window. */
	const looses = () => {
		lifted = null;
		rests();
		if (game.menu) game.menu.ware = undefined;
	};
	addEventListener('blur', () => {
		keys.clear();
		game.blocking = hands.holding = false;
		// Or an arrow would go off as the player looks away.
		if (aims.held) aims.lets = true;
		looses();
	});
	addEventListener('contextmenu', (e) => e.preventDefault());
	document.addEventListener('pointerlockchange', () => {
		if (document.pointerLockElement === canvas) game.awake = !kept.halted && !stood;
		else {
			keys.clear();
			looses();
			// Escape gives the pointer back and is told of no other way. So does another window, which takes the focus, though maybe a moment later.
			setTimeout(() => document.hasFocus() && document.pointerLockElement !== canvas && stop(), 120);
		}
	});
	canvas.addEventListener('mousedown', (e) => {
		if (!game.awake && document.pointerLockElement !== canvas) return void (e.button === 0 && rest(game.rest.click(...spot(e, canvas))));
		if (kept.halted || pends()) return;
		if (document.pointerLockElement !== canvas) return hold(canvas);
		game.awake = true;
		if (game.map) return void (e.button === 0 && pin(game));
		if (game.book || game.menu) {
			if (game.menu && e.button === 2) {
				if (!game.pack.hand || game.photo) return act(game);
				rests();
				return layer(game.menu);
			}
			if (e.button !== 0) return;
			const empty = !game.pack.hand;
			const to = game.book ? press(game) : e.shiftKey ? halve(game) : click(game);
			lifted = game.menu && empty && game.pack.hand ? { x: game.menu.x, y: game.menu.y } : null;
			return void (to && visit(game, to));
		}
		// Nothing is fought in the soul realm.
		if (game.realm.in) return;
		if (game.dig.out) return void (e.button === 0 && (game.dig.strikes = true));
		const work = game.trades.find((t) => t.out);
		if (work) return void (e.button === 0 && (work.strikes = work.holds = true));
		if (game.smith.out) return void (e.button === 0 && (game.smith.strikes = true));
		if (e.button === 2) keys.add('Block');
		if (game.rolls) return;
		// What is behind a shield strikes with that.
		if (e.button === 0 && game.blocking && game.shield.up) return void (game.shield.asks = true);
		if (game.pack.bow) {
			if (e.button === 0) aims.held = aims.fresh = true;
			if (e.button === 2) {
				aims.lets = true;
				game.blocking = game.pack.shield !== null && !hands.works;
			}
			return;
		}
		// A sword at the hip is drawn rather than swung with nothing.
		if (e.button === 0 && game.pack.sword && game.shield.sheathed && !game.shield.busy && !hands.works) game.sheathes = 'draw';
		else if (e.button === 0 && hands.pole === 'wand') game.flicks = true;
		else if (e.button === 0) hands.start('swing');
		// Flying a kite, it tugs at the string.
		if (e.button === 2 && !game.flies) game.blocking = (hands.armed && hands.pole !== 'wand') || (game.pack.shield !== null && !hands.works);
	});
	addEventListener('mouseup', (e) => {
		if (e.button === 2) {
			rests();
			keys.delete('Block');
			game.blocking = false;
		}
		if (e.button === 0) {
			aims.held = false;
			for (const t of game.trades) t.holds = false;
			drop(game, lifted);
			lifted = null;
		}
	});
	const wheel = new Wheel();
	/** Whether the wheel is free to go through the spells. */
	const idle = () => game.awake && !game.book && !game.menu && !game.realm.in && !game.rolls && !game.dig.out && !game.altar.talk && !game.desk.talk && !game.speaks.talk && game.life.dead === null && hands.move?.name !== 'cast';
	addEventListener(
		'wheel',
		(e) => {
			if (pends()) return;
			if (game.map) nearer(game.map, Math.exp(-Math.sign(e.deltaY) * 0.15));
			else if (game.flies && !game.menu) game.string = Math.min(STRINGS[1], Math.max(STRINGS[0], game.string * Math.exp(-Math.sign(e.deltaY) * 0.08)));
			else if (idle()) {
				const way = wheel.turn(e.deltaY, e.timeStamp);
				if (!way) return;
				game.spell = step(game.quick, game.spell, way);
				game.choosing = SHOWS;
			}
		},
		{ passive: true },
	);
	addEventListener('pointermove', (e) => {
		if (!game.awake && document.pointerLockElement !== canvas) canvas.style.cursor = cursor(game.rest.point(...spot(e, canvas)) ? 'click' : 'normal');
		if (document.pointerLockElement !== canvas || pends()) return;
		const dots = canvas.width / canvas.clientWidth;
		const [x, y] = moved(e);
		if (game.map) return pan(game.map, x * dots, y * dots);
		if (game.book) return glide(game, x * dots, y * dots);
		if (game.menu) return point(game, x * dots, y * dots);
		const [across, up] = turns();
		me.yaw -= x * across;
		me.pitch = Math.min(UP, Math.max(DOWN, me.pitch - y * up));
	});
}
