import type { Scene } from 'three';
import type { Arrows } from '../arrows';
import { holder, known, token } from '../account';
import { halts, held, joined, kept, lingers, overtaken, stores } from '../roster';
import { Body, here, type Game } from '../game';
import { allied, called, equip } from '../systems/foes';
import { owned, SHARED } from '../save';
import { isKite } from '../kite';
import { lands } from '../lying';
import { written } from '../health';
import { dress } from '../menu';
import { SWORD } from '../pack';
import { settings } from '../settings';
import { PAGE, tally } from '../tally';
import { blocks } from '../systems/crowd';
import { RUN, RADIUS, WALK, clears } from '../walker';
import { TALL } from '../foe';
import { barred } from '../closing';
import { GATES, gated, ground, over } from '../valley';
import { Face } from '../ui';
import { words } from '../words';
import { acts } from './acts';
import { band, goes, looks, pack as wolves } from './band';
import { Barter } from './barter';
import { Common } from './common';
import { Fellow, type Shape } from './fellow';
import { Foes } from './foes';
import { Gates } from './gates';
import { Herd } from './herd';
import { Link, type Look } from './link';
import { SPAN } from '../dungeon';
import { levelOf } from '../stairs';
import { beside, Cage } from './cage';
import { Marks } from './marks';
import { BUSH, PICK } from '../claims';
import { Lodes } from './veins';
import { Own, type Bearing } from './own';
import { parted } from './parted';
import { heard } from '../risen';
import { Stray } from './stray';
import { Teller } from './teller';
import { Clock, hears, heeds, hour, key, nears, plays, told, type Known, type Seen } from './track';
import { DEV, HZ, SERVER, fetches, offers, zone as load, type Zone } from './zone';

/** From how near others have a body, how much further off they lose it, and from how near they are moved each frame and are named, in metres. */
const [SEEN, KEEPS, NEAR, NAMED] = [110, 15, 40, 30];
/** How many have a body at once, the nearest first. */
const BODIES = 24;
/** How much nearer one who goes with a player has to be than a player to have one first, in metres. */
const LAST = 15;
/** How long after a blow the next still follows on from it, in seconds. */
const ROW = 1.4;
/** How many frames go by between one look at what was done to the dungeon and the next. */
const TELLS = 5;
/** How long the page may be hidden before the player leaves, in milliseconds. */
const HIDDEN = 8000;
/** How often it is looked whether the player has changed clothes, in seconds. */
const LOOKS = 0.3;
/** How long the line may be gone before the page has creatures of its own again, in seconds. */
const ALONE = 5;
/** How long until what could not be fetched is asked for again, for one who is always online, in milliseconds. */
const AGAIN = 5000;

/** How near the player's eyes a body is not drawn, in metres. */
const WITHIN = 0.28;

const NEWS = { on: 'online.on', lost: 'online.lost', sign_in: 'online.sign_in', full: 'online.full', old: 'online.old', elsewhere: 'online.elsewhere' } as const;

type Place = ReturnType<typeof here>;

interface Member {
	name: string;
	look: Shape;
	/** What of the look needs a body made anew, and what is worn. */
	body: string;
	worn: string;
}

/** One line of `ZoneClient.members`. */
export function member(line: string): [of: string, member: Member] {
	const [id, ally, name, kind, gone, held, worn] = line.split('\t');
	return [key(id, ally), { name, look: { kind, gone: Number(gone), held, worn: worn ? worn.split(',') : [] }, body: `${name} ${kind} ${gone}`, worn }];
}

const asked = () => DEV && new URLSearchParams(location.search).has('online');
/** Whether the player is to be online, if it can be had. An account's characters always are. */
export const joins = (): boolean => offers && (owned() !== null || !settings.alone || asked());

/** Shares the valley and the dungeon with everyone who is there, if the player wants to. `pass` goes before each frame, with the time gone by even when all else stands still, `burn` within it once the player's own torch is seen to, and `tell` after it. */
export function online(game: Game, scene: Scene): { pass: (dt: number) => void; burn: () => void; tell: () => void } {
	const nothing = { pass: () => {}, burn: () => {}, tell: () => {} };
	if (!offers) return nothing;
	const { energy, feet, hands, life, mana, me, pack, stage } = game;
	if (joins()) void fetches().catch(() => {});
	const { camera } = stage;
	let shared: { zone: Zone; link: Link; own: Own; gates: Gates; marks: Marks; herd: Herd; foes: Foes; teller: Teller; barter: Barter } | null = null;
	let loading = false;
	/** Whether it was given up for now: nobody is signed in, or it cannot be had. */
	let off = false;
	let failed = false;
	/** Whether nothing is left on the server of who was in this slot before, whose sheet it would be. */
	let clean = false;
	/** The place the zone has the player in. */
	let entered: Place | null = null;
	/** Whether they have been told that they are online. */
	let greeted = false;
	/** Whether the zone has told this page of the valley, which is its own no more. */
	let ever = false;
	let gone = 0;
	/** For how long an account's character has been without the zone, whether for a doorway, whether it ever had it, and whether there was no place. */
	const line = { away: 0, door: false, ever: false, full: false };
	/** Where they last stood, which is not in the realm of souls. */
	const foot = { x: feet.x, y: feet.y, z: feet.z };
	const had = game.warren.marks();
	const did = acts(game);
	let real = 0;
	let clock = new Clock();
	const tracks = new Map<string, Known>();
	const fellows = new Map<string, { of: Fellow | Stray; is: Member; tag: HTMLCanvasElement | null; hides: boolean; owed: number }>();
	let members = new Map<string, Member>();
	/** The arrows others have loosed, which are only to be seen. */
	const flown: Partial<Record<Place, Arrows>> = {};
	/** Whether the zone was last told of anyone who goes with the player. */
	let led = false;
	let changes = -1;
	let [frame, since, worn] = [0, 0, ''];
	const face = new Face(document.createElement('canvas'));

	const look = (): Look => {
		const { [SWORD]: held, ...rest } = pack.worn.by_slot;
		return { worn: [...Object.values(rest).map((i) => i.item_ref).filter((ref) => !isKite(ref)), ...(game.flies ? [game.flies] : [])], held: held?.item_ref ?? '', allies: looks(game, band(game)) };
	};

	/** The player's blows, counted as they begin. */
	const strikes = { of: null as object | null, count: 0, step: 0, ago: Infinity };
	function strike(dt: number): void {
		strikes.ago += dt;
		const move = hands.move?.name === 'swing' ? hands.move : null;
		if (move && move !== strikes.of) Object.assign(strikes, { count: strikes.count + 1, step: strikes.ago < ROW ? strikes.step + 1 : 0, ago: 0 });
		strikes.of = move;
	}
	/** The player's arrows, counted as they leave the string. */
	const shots = { was: '', count: 0 };
	function loose(): void {
		const { phase } = game.aims.archer;
		if (phase === 'loose' && shots.was !== phase) shots.count++;
		shots.was = phase;
	}
	let done = did();
	const bearing = (): Bearing => ({ yaw: me.yaw + Math.PI, pitch: me.pitch, blows: strikes.count, step: strikes.step, guarding: game.blocking, sheathed: !hands.armed, shots: shots.count, drawn: done.spell ? game.gathered : game.aims.archer.shows, ...done, dead: game.life.dead !== null, string: game.flies ? game.string : 0, tugs: !!game.flies && game.keys.has('Block'), minion: game.minions.length > game.hounds.length, ...(game.realm.in ? { drawn: 0, spell: 0 } : {}) });

	/** What only this page knows of is gone round before the zone is asked: beasts, which are each player's own, other players, shut gates and houses. */
	function free(at: { x: number; y: number; z: number }, dx: number, dz: number, dt: number): [number, number] {
		const step = RUN * dt;
		const to = { x: at.x + dx * step, y: at.y, z: at.z + dz * step };
		const still = !dx && !dz;
		for (const o of blocks(game, to, still)) if (Math.abs(at.y - o.y) <= TALL) clears(to, o);
		gated(to, RADIUS);
		if (game.outside) barred(at, to, RADIUS, game.hours, game.ajar);
		const [x, z] = [(to.x - at.x) / step, (to.z - at.z) / step];
		// Who only makes way steps aside no faster than they walk.
		const long = Math.max(1, Math.hypot(x, z) / (still ? WALK / RUN : 1));
		return [x / long, z / long];
	}
	const lift = (at: { x: number; y: number; z: number }) => Math.max(0, ground(at) + over(at.x, at.z) - at.y);

	/** Where the player is, if others can be there: a dungeon of their own is theirs alone. */
	const place = (): Place | null => (joins() && (game.outside || game.seed === SHARED) ? here(game) : null);

	async function start(): Promise<void> {
		// Its own zone takes anyone.
		if (!DEV && !held(game) && !(await token())) {
			off = true;
			return void pack.news.push(words(NEWS.sign_in));
		}
		const zone = await load();
		const link = new Link(SERVER!, zone, async () => {
			const has = (await token()) ?? '';
			// Another page may have signed in as someone else, whose characters these are not.
			return { name: known ?? '', token: held(game) && holder(has) !== owned() ? '' : has };
		});
		const teller = new Teller(zone, (f) => link.send(f), tally, overtaken);
		const barter = new Barter(game, zone, (f) => link.send(f), tally, (id) => members.get(key(id, 0))?.name, () => stores(game));
		const own = new Own(zone, (f) => link.send(f), free, lift);
		const gates = new Gates(GATES, game.warren, zone, (f) => link.send(f));
		const lodes = new Lodes();
		const picked = new Lodes(PICK);
		const bushes = new Lodes(BUSH);
		const cage = new Cage(zone, (f) => link.send(f));
		const marks = new Marks(game.warren, zone, (f) => link.send(f), had, cage);
		const herd = new Herd(zone, (f) => link.send(f), HZ);
		const foes = new Foes(game, { valley: scene, dungeon: stage.world }, zone, (f) => link.send(f), (from, to, pull) => flown[entered!]!.loose(from, to, pull));
		link.ongone = () => {
			barter.parts();
			game.barter = null;
			foes.clear();
			game.host = null;
			game.cage = cage.now = null;
			herd.clear();
			own.reset();
			clear();
			teller.ends();
			game.lying.parts();
			if (kept.line) kept.line = false;
			kept.changed();
		};
		link.onwelcome = () => {
			game.lying.on = entered;
			if (!held(game)) return;
			joined(game.slot!);
			teller.begins();
			game.barter = barter;
		};
		link.onown = () => {
			if (teller.hears()) {
				dress(game);
				for (const e of allied(game)) if (Body[e] && !called(e)) equip(game, e);
			}
			barter.settles();
			if (kept.halted) link.leave();
		};
		link.ontable = () => barter.hears();
		link.onthings = () => {
			// Each time it joins it is told all of it, and what was asked before is lost.
			const common = (game.ledger as Common | null) ?? new Common(zone, (f) => link.send(f));
			common.hear();
			game.ledger = game.arbiter = common;
			ever = true;
			game.lying.hears(zone.lies());
			// In the dungeon the doors of the barrows are not told of.
			if (entered === 'valley') {
				gates.hear();
				const lines = zone.marks();
				for (const shared of [lodes, picked, bushes]) shared.hear(lines);
				[game.lodes, game.picked, game.bushes] = [lodes, picked, bushes];
			} else {
				marks.hear();
				game.cage = cage.now && cage;
			}
			herd.bitten();
			foes.hears();
		};
		link.onnews = (news) => {
			// Of two pages of one account the one that is seated saves.
			if (news === 'elsewhere' || (news === 'on' && !kept.halted)) kept.ended = news === 'elsewhere';
			const theirs = held(game);
			// What it saved while it stood still is no newer than what the other did.
			if (theirs && news === 'elsewhere' && !kept.halted) halts();
			if (theirs && news === 'on') kept.line = true;
			if (theirs && (news === 'old' || news === 'on')) kept.stale = news === 'old';
			if (news === 'out' || (theirs && news === 'elsewhere')) kept.halted = news;
			// Why an account's game stands still is on its screen.
			else if (theirs ? news === 'on' && !greeted : news !== 'on' || !greeted) pack.news.push(words(NEWS[news]));
			line.full = news === 'full';
			greeted = news === 'on';
			kept.changed();
		};
		link.onheard = (tick) => {
			own.heard();
			clock.hear(tick);
			herd.hear(tick);
			foes.hear(tick, link.me);
			hears(tracks, tick, told(zone.others()).filter(([, { below }]) => below === (entered === 'dungeon')));
			if (zone.changes() === changes) return;
			changes = zone.changes();
			members = new Map(zone.members().map(member));
		};
		feet.leads = (dt, dx, dz, jumps) => {
			// A doorway has taken them out of the valley before this frame knows it.
			if (!link.on || entered !== 'valley' || place() !== entered || game.life.dead !== null) return false;
			// While the pack is open the player stands still, but the valley does not.
			const on = dt > 0 ? 1 : 0;
			return own.walk(feet, real, dx * on, dz * on, jumps && dt > 0, bearing());
		};
		// A hidden page draws no frames, so it would stand there until the zone lost patience.
		let hides: ReturnType<typeof setTimeout> | undefined;
		document.addEventListener('visibilitychange', () => {
			clearTimeout(hides);
			if (document.hidden)
				hides = setTimeout(() => {
					entered = null;
					link.leave();
				}, HIDDEN);
			else link.wakes();
		});
		globalThis.addEventListener?.('online', () => link.wakes());
		for (const [at, into] of [['valley', scene], ['dungeon', stage.world]] as const) {
			const { arrows, ground } = game.lies[at];
			into.add((flown[at] = arrows.elsewhere(ground)).mesh);
		}
		shared = { zone, link, own, gates, marks, herd, foes, teller, barter };
	}

	function lose(id: string): void {
		const f = fellows.get(id)!;
		f.of.dispose();
		f.tag?.remove();
		fellows.delete(id);
	}

	function clear(): void {
		for (const id of [...fellows.keys()]) lose(id);
		tracks.clear();
		members.clear();
		changes = -1;
		clock = new Clock();
		heeds(game, fellows);
		game.eyes = [];
		game.others = [];
		(game.arbiter as Common | null)?.parts();
		game.ledger = game.arbiter = null;
		for (const of of Object.values(flown)) for (const a of of.list) of.take(a);
		[worn, led] = ['', false];
	}

	function tag(name: string): HTMLCanvasElement {
		const made = face.word(name, 11, '#d8ccb0');
		const canvas = document.body.appendChild(document.createElement('canvas'));
		[canvas.width, canvas.height] = [made.width, made.height];
		canvas.getContext('2d')!.drawImage(made, 0, 0);
		canvas.className = 'told';
		canvas.style.cssText = 'position:fixed;left:0;top:0;z-index:1;pointer-events:none;image-rendering:pixelated;display:none';
		return canvas;
	}

	/** One as they are to be seen, who may ride in the lift with the player. */
	function near(seen: Seen): Seen {
		const { stops, warren } = game;
		return stops && warren.shaft && !game.outside ? beside(seen, warren.shaft, levelOf(Math.floor(feet.x / SPAN)), stops) : seen;
	}

	/** Which wolf's body someone has, if they are one that was raised. */
	const howls = (id: string) => ((h) => (h?.kind === 'wolf' ? h : null))(heard(members.get(id)!.look.kind));

	/** Gives a body to who has come near, one a frame, and takes it from who has gone. */
	function gather(): void {
		const far = ({ seen }: { seen: Seen }) => {
			const { x, z } = near(seen);
			return Math.hypot(x - feet.x, z - feet.z);
		};
		const turn = ([id, t]: [string, { seen: Seen }]) => far(t) + (plays(id) ? 0 : LAST);
		for (const [id, f] of fellows) {
			const [t, is] = [tracks.get(id), members.get(id)];
			if (!t?.track || !is || far(t) > SEEN + KEEPS || is.body !== f.is.body || f.of.risen) lose(id);
			else if (is !== f.is) {
				if (is.look.held !== f.is.look.held) f.of.hold(is.look.held);
				if (is.worn !== f.is.worn) f.of.dress(is.look);
				f.is = is;
			}
		}
		if (fellows.size >= BODIES) return;
		const [next] = [...tracks].filter(([id, t]) => t.track && members.has(id) && !fellows.has(id) && far(t) < SEEN && (game.wolves || !howls(id))).sort((a, b) => turn(a) - turn(b));
		if (!next) return;
		const [id, { seen }] = next;
		const is = members.get(id)!;
		const wolf = howls(id);
		const into = entered === 'valley' ? scene : stage.world;
		fellows.set(id, { of: wolf ? new Stray(game, into, near(seen), wolf.face ?? 0, is.look.gone) : new Fellow(game, into, id, is.name, near(seen), is.look, (from, to, pull) => flown[entered!]!.loose(from, to, pull), plays(id)), is, tag: plays(id) ? tag(is.name) : null, hides: false, owed: 0 });
	}

	function move(dt: number): void {
		clock.update(dt, HZ);
		if (clock.told) game.hours = nears(game.hours, hour(clock.now), dt);
		if (game.flock) game.flock.now = clock.now;
		gather();
		let n = 0;
		for (const [id, f] of fellows) {
			f.owed += dt;
			const { seen: last, track } = tracks.get(id)!;
			const seen = near(last);
			const moves = track!.at(clock.now);
			const away = Math.hypot(seen.x - feet.x, seen.z - feet.z);
			if (away > NEAR && (frame + n++) % 4) continue;
			f.of.update(f.owed, { ...moves, seen: near(moves.seen) }, plays(id) ? [camera.position] : [camera.position, ...game.eyes]);
			// Whoever still comes to be about the player's own eyes is not seen from within.
			f.of.visible = Math.hypot(f.of.at.x - camera.position.x, f.of.at.z - camera.position.z) > WITHIN;
			f.owed = 0;
		}
		flown[entered!]!.update(dt, (_, from, to) => {
			const wall = game.ground.struck(from, to);
			return wall && { at: wall.at, held: { holds: () => true } };
		}, feet);
		heeds(game, fellows);
		game.eyes = [...fellows].filter(([id]) => plays(id)).map(([, { of }]) => of.eyes);
		game.others = [...tracks].flatMap(([id, { seen }]) => (plays(id) && members.has(id) ? [{ id: Number(id.split('/')[0]), x: seen.x, y: seen.y, z: seen.z, name: members.get(id)!.name, dead: seen.dead }] : []));
	}

	const run = {
		pass(dt: number) {
			[real, frame] = [dt, frame + 1];
			game.apart = !game.arbiter && place() !== null && (ever || held(game));
			clean ||= !held(game) || !lingers(game.slot!);
			const wants = clean ? place() : null;
			if (!game.realm.in) Object.assign(foot, { x: feet.x, y: feet.y, z: feet.z });
			done = did();
			if (held(game)) kept.line ??= false;
			// Turned off and on again, it is tried anew.
			if (settings.alone) off = false;
			if (wants && !shared && !loading && !off) {
				loading = true;
				void start()
					.catch((e) => {
						console.warn('the game is not shared', e);
						off = true;
						if (held(game)) setTimeout(() => (off = false), AGAIN);
						if (!failed && !held(game)) pack.news.push(words(NEWS.lost));
						failed = true;
					})
					.finally(() => (loading = false));
			}
			if (!shared) return;
			const { foes, gates, herd, link, marks, own, zone } = shared;
			link.waits(dt);
			if (wants !== entered) {
				line.door = !!wants && !!entered;
				entered = wants;
				link.leave();
				const from = () => {
					own.asks(foot);
					return { ...foot, y: game.due?.y ?? foot.y, below: entered === 'dungeon', look: look() };
				};
				if (wants) link.enter(from, held(game) ? { slot: game.slot!, page: PAGE } : null);
			}
			gone = link.on ? 0 : gone + dt;
			if (link.on) game.flock = { of: herd, now: clock.now };
			else if (!wants || (gone > ALONE && !held(game))) game.flock = null;
			game.host = link.on ? foes : null;
			if (!link.on) return;
			strike(dt);
			loose();
			if (entered === 'valley') gates.tell();
			else if (frame % TELLS === 0) marks.tell();
			const all = band(game);
			// Told once that there is nobody any more.
			const raised = wolves(game);
			const some = all.length + raised.length > 0;
			if (some || led) zone.band(goes(all, raised));
			led = some;
			since += dt;
			if (since > LOOKS) {
				since = 0;
				const now = look();
				const told = JSON.stringify(now);
				if (told !== worn) link.send(zone.look(now.worn, now.held, now.allies));
				worn = told;
			}
			if (game.rides || entered === 'dungeon') own.carried(foot, dt, bearing());
			else if (game.life.dead !== null) own.lies(dt, bearing());
			move(dt);
			lands(game.lying, entered && flown[entered], dt);
			foes.run(dt, clock.now, [...tracks].flatMap(([id, { seen }]) => (plays(id) && !seen.dead ? [seen] : [])));
		},
		burn() {
			for (const { of } of fellows.values()) for (const f of [of.fire, of.shines]) if (f) game.fires.push(f);
		},
		tell() {
			if (shared?.link.on && held(game)) {
				const { barter, teller } = shared;
				barter.run(real);
				teller.tick(real, { health: written(life), energy: energy.now, mana: mana.now });
				if (teller.idle) barter.tells();
			}
			const { canvas } = stage;
			const [wide, high] = [canvas.clientWidth, canvas.clientHeight];
			const scale = wide / canvas.width;
			let n = 0;
			for (const f of fellows.values()) {
				if (!f.tag) continue;
				const { style, width, height } = f.tag;
				const at = f.of.over;
				const away = at.distanceTo(camera.position);
				// Whether something is between is looked at now and then, for one after another.
				if (away < NAMED && (frame + n) % 12 === 0) f.hides = game.ground.struck(camera.position, at, true) !== null;
				n++;
				const p = at.clone().project(camera);
				const shows = away < NAMED && !f.hides && p.z < 1 && Math.abs(p.x) < 1.1 && Math.abs(p.y) < 1.1 && !game.menu && !game.map && !game.book && game.awake;
				style.display = shows ? '' : 'none';
				if (!shows) continue;
				[style.width, style.height] = [`${width * scale}px`, `${height * scale}px`];
				const [x, y] = [((p.x + 1) / 2) * wide - (width * scale) / 2, ((1 - p.y) / 2) * high - height * scale];
				style.transform = `translate(${Math.round(x / scale) * scale}px,${Math.round(y / scale) * scale}px)`;
			}
		},
	};
	/** Whatever goes wrong here, a guest's game goes on alone, and an account's stands still until it is tried anew. */
	let broke = false;
	const guarded = (what: () => void) => {
		if (broke) return;
		try {
			what();
		} catch (e) {
			broke = true;
			game.apart = ever || held(game);
			console.error('the valley is no longer shared', e);
			if (held(game))
				setTimeout(() => {
					entered = null;
					broke = false;
				}, AGAIN);
			else feet.leads = null;
			shared?.link.leave();
		}
	};
	/** Has the game of an account's character stand still for as long as the zone does not have it. */
	const stands = (dt: number) => {
		const needs = held(game) && place() !== null;
		const on = !broke && !!shared?.link.on;
		line.away = on || !needs ? 0 : line.away + dt;
		line.ever ||= on;
		if (on) line.door = false;
		const now = needs ? parted({ ...line, on, old: kept.stale }) : null;
		if (now === kept.parts) return;
		kept.parts = now;
		kept.changed();
	};
	return { pass: (dt) => (guarded(() => run.pass(dt)), stands(dt)), burn: () => guarded(run.burn), tell: () => guarded(run.tell) };
}
