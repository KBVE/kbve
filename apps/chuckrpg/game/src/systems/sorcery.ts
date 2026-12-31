import { Vector3 } from 'three';
import { blotting } from '../blots';
import { BOOK, written, type Caster, type Does, type Look } from '../book';
import { EARLY, Kept, kick } from '../castfeel';
import { Circle } from '../circle';
import { Conjury, chilled } from '../conjury';
import type { Landed } from '../flight';
import { Struck, targets, type Game, type System } from '../game';
import { free } from '../craft';
import { FULL } from '../draw';
import { charms, potency } from '../potency';
import { SPELL, scene as shared } from '../psx';
import { FLASK, SWORD, kind, type Ref } from '../pack';
import { learnsWand, practised } from '../practice';
import { spelldb } from '../rows';
import { Held, burn, trunk } from '../smite';
import { COLD, COSTS, GATHERS, LEAST, RESTS, SPELLS, blast, type Spell, type Written } from '../sorcery';
import { WAND, WANDS } from '../staves';
import { USES } from '../wear';
import { words } from '../words';
import { shatter, type spell } from './spell';
import { wears } from './wear';

/** How far round a whole fireball hurts, in metres, and how long those beside burn, as a share. */
const { radius: NEAR, burn_share: BESIDE } = spelldb.fireball.splash;
/** For how much of its light a spell that was done is still told of as whole, so that others are sure to hear of it. */
const TELLS = 0.4;
/** The same of one in the book, in seconds. */
const LINGERS = 0.3;
/** The longest that one gathers by a press and does not have to be held, in seconds. */
const PRESS = 0.6;
/** How far into its flick the wand looses, in seconds. */
const UP = 0.09;
const least = (s: Spell) => (s === 'fireball' ? LEAST : written(s) && !BOOK[s].fills ? (BOOK[s].least ?? 0) : 1);

/** The spells that run on mana. */
export function sorcery(game: Game, { draw, palm, tip, aim }: ReturnType<typeof spell>): System {
	const { feet, hands, life, mana, pack, rod } = game;
	const { canvas, renderer, world } = game.stage;
	const seen = new Conjury(game);
	world.add(...seen.meshes);
	game.self.push(...seen.meshes);
	game.later.push(...seen.meshes);
	const circle = new Circle(game);
	world.add(...circle.meshes);
	game.self.push(...circle.meshes);
	game.later.push(...circle.meshes);
	const blots = blotting(game);

	/** How far what the hand holds has gathered, 0 to 1. */
	let gathered = 0;
	let was: object | null = null;
	/** Whether the hand is out for a spell that has all but rested. */
	let rests = false;
	/** How strong the hand the last fireball left made it. */
	let strong = 1;
	const held = new Held(game);
	/** The last in the book that was let go, and for how much longer others are told of it as whole, in seconds. */
	let done: { of: Written; left: number } | null = null;

	function lands({ at, way, much, middle, met, normal, wall }: Landed): void {
		const { burns, ...whole } = blast(much);
		const [worth, splash] = [whole.worth * strong, whole.splash * strong];
		if (met) burn(game, met.e, met.on.limb, met.on.at, way, worth, burns);
		for (const e of targets(game)) {
			if (e === met?.e) continue;
			const foe = Struck[e];
			const limb = foe.limbs.filter((l) => l.health > 0).sort((a, b) => a.follow().a.distanceTo(middle) - b.follow().a.distanceTo(middle))[0];
			if (!limb) continue;
			const on = limb.a.clone().lerp(limb.b, 0.5);
			const far = on.distanceTo(middle);
			if (far > NEAR * (0.5 + 0.5 * much) || game.ground.struck(middle, on)) continue;
			burn(game, e, limb, on, on.clone().sub(middle).normalize(), splash, burns * BESIDE);
		}
		const { x, z } = game.stage.camera.position;
		game.jolt.x += 0.035 * much * Math.max(0, 1 - Math.hypot(at.x - x, at.z - z) / 8);
		if (game.outside) return;
		shatter(game, met ? null : (wall?.of ?? null), at, way, 0.35 + 0.4 * much, Math.max(1, Math.round(worth)));
		game.blasts.push({ at: middle, normal, r: 0.6 + 0.5 * much });
	}

	/** How strong a spell is from what is in hand. */
	const power = (s: Spell) => potency(hands.staffed ? pack.staff : null, s, charms(pack));

	/** Whether the staff has yet to wear by the last spell: were it to break at once, that would lose what it had of it. */
	let tires = false;
	/** Takes the mana for a spell. */
	const spends = (much: number) => {
		mana.spend(much);
		tires = hands.staffed;
	};

	/** Has the cold hurt all it reaches and hold them where they stand. What burns goes out. */
	function freeze(): void {
		for (const e of chilled(game, feet)) {
			const foe = Struck[e];
			const way = new Vector3(foe.at.x - feet.x, 0, foe.at.z - feet.z).normalize();
			const limb = trunk(e);
			foe.hit(way, 0.5);
			if (limb) {
				learnsWand(game, COLD.worth);
				foe.cut(limb, COLD.worth * power('frost-nova') * practised(game, 'wandcraft'), way, true);
			}
			held.hold(e, COLD.holds);
		}
	}

	/** The spells that are in the book. */
	const opens = new Map<Written, { look: Look; does: Does }>();
	const by = (s: Spell, hand = palm()): Caster => {
		let way: Vector3 | null = null;
		// Aimed only once it is asked for: finding what is looked at is dear, and most frames nothing is cast.
		return { hand, get way() { return (way ??= aim(hand)); }, foot: new Vector3(feet.x, feet.y, feet.z), own: true, power: power(s) };
	};
	for (const s of SPELLS.filter(written)) {
		const look = BOOK[s].look(game);
		opens.set(s, { look, does: BOOK[s].does(game, look, held) });
		world.add(...look.meshes);
		game.self.push(...look.meshes);
		// Drawn once at the start, or the first to be cast would stop the game.
		game.later.push(...look.meshes);
	}

	/** The rune being read, and the spell that was chosen before it. */
	let reads: { ref: Ref; was: Spell } | null = null;
	/** What a spell takes of the mana there is: nothing out of a rune. */
	const costs = (s: Spell) => (reads ? 0 : COSTS[s]);

	/** Begins to read the rune that was opened, and puts back the spell chosen before once it is read. */
	function read(): void {
		const ref = game.reads;
		game.reads = null;
		if (ref && !reads && free(game) && pack.count(ref)) {
			reads = { ref, was: game.spell };
			game.spell = kind(ref).spell!.spell_ref as Spell;
			hands.holding = true;
			hands.start('cast');
		} else if (reads && (hands.move?.name !== 'cast' || game.spell !== kind(reads.ref).spell!.spell_ref)) {
			if (game.spell === kind(reads.ref).spell!.spell_ref) game.spell = reads.was;
			reads = null;
			hands.holding = false;
		}
	}

	/** Why a spell cannot be cast now, if it cannot. */
	function hinders(spell: Spell): Parameters<typeof words>[0] | null {
		if (game.rests[spell]) return 'news.rests';
		if (mana.now < costs(spell) * least(spell)) return 'news.no_mana';
		if (spell === 'mending-light') return life.now >= life.most ? 'news.unhurt' : null;
		return written(spell) ? (opens.get(spell)!.does.no?.() ?? null) : null;
	}

	/** Has it felt and seen that a spell is let go. */
	function lets(s: Spell, much = 1): void {
		circle.looses();
		game.jolt.x += kick(s, much);
	}

	/** Lets go one that is in the book, gathered so far. */
	function looses(s: Written, much: number, now = by(s)): void {
		const { does, look } = opens.get(s)!;
		if (reads) pack.take(reads.ref);
		else spends(COSTS[s] * (BOOK[s].fills ? 1 : much));
		if (RESTS[s]) game.rests[s] = RESTS[s];
		look.looses(now, much);
		does.looses(now, much);
		lets(s, much);
	}

	/** Gathers one that is in the book. */
	function gathers(s: Written, dt: number): void {
		const { fills, gathers: long = GATHERS[s], least = 0, stands } = BOOK[s];
		if (game.rides || game.rolls || (stands && (!feet.grounded || game.strides.lengthSq() > 0.04))) {
			hands.holding = false;
			return void (gathered = -1);
		}
		if (fills || hands.holding) {
			// One that takes a while has to be held; the rest come of a press.
			if (fills && !hands.holding && long > PRESS) return void (gathered = -1);
			gathered = Math.min(1, gathered + dt / long, fills || reads ? 1 : mana.now / Math.max(1e-3, COSTS[s]));
			// One that is read goes as soon as it is whole.
			if ((!fills && !reads) || gathered < 1) return;
		} else if (gathered < least) return void (gathered = -1);
		looses(s, gathered);
		if (fills) done = { of: s, left: LINGERS };
		hands.holding = false;
		gathered = -1;
	}

	const kept = new Kept();
	/** Whether the key was down a frame ago. */
	let down = false;
	/** How long until the hand is free and the spell chosen has rested, in seconds. */
	const waits = () => Math.max(game.rests[game.spell] ?? 0, hands.move ? hands.move.plan.length - hands.move.t : 0);
	/** Keeps a press that came while the hand was still busy and did not outlast that. One that has to be held is not cast by a press. */
	function early(now: number): void {
		const { spell } = game;
		const press = GATHERS[spell] <= PRESS && (spell === 'frost-nova' || (written(spell) && BOOK[spell].fills));
		if (hands.holding && !down && press && !(hands.move?.name === 'cast' && hands.move !== was)) kept.press(spell, now, waits());
		down = hands.holding;
		if (kept.due(spell, now, waits()) && life.dead === null && !hands.move) hands.start('cast');
	}

	/** Gathers what the hand is held out for, and lets it go. */
	function cast(dt: number, now: number): void {
		const { move } = hands;
		const casts = move?.name === 'cast' && game.spell !== 'blood-spike' ? move : null;
		const hand = palm();
		if (casts && casts !== was) {
			gathered = 0;
			const no = hinders(game.spell);
			// The hand takes as long to come out as so short a rest does.
			if (no === 'news.rests' && game.rests[game.spell]! <= EARLY) rests = true;
			else if (no) {
				pack.news.push(words(no));
				hands.holding = false;
				was = casts;
				gathered = -1;
			}
		}
		was = casts;
		if (!casts) gathered = 0;
		if (gathered < 0) return;
		if (!casts) return;
		if (rests && game.rests[game.spell]) return;
		rests = false;
		if (written(game.spell)) return gathers(game.spell, dt);
		if (game.spell === 'fireball') {
			if (hands.holding) {
				gathered = Math.min(1, gathered + dt / GATHERS.fireball, mana.now / COSTS.fireball);
				seen.gathers('fireball', hand, now);
			} else {
				if (gathered >= LEAST) {
					spends(blast(gathered).cost);
					strong = power('fireball');
					seen.throws(hand, aim(hand), gathered);
					lets('fireball', gathered);
				}
				gathered = -1;
			}
			return;
		}
		if (game.spell === 'frost-nova') {
			if (!feet.grounded || game.rides || game.rolls) return void (gathered = -1);
			gathered = Math.min(1, gathered + dt / GATHERS['frost-nova']);
			seen.gathers('frost-nova', hand, now);
			if (gathered < 1) return;
			spends(COSTS['frost-nova']);
			game.rests['frost-nova'] = RESTS['frost-nova'];
			// Before anyone is moved by it: others are shown whom it reaches by where they stood.
			seen.freezes();
			freeze();
			lets('frost-nova');
			hands.holding = false;
			gathered = -1;
			return;
		}
		if (!hands.holding || !feet.grounded || game.rides || game.rolls || game.strides.lengthSq() > 0.04) {
			hands.holding = false;
			gathered = -1;
			return;
		}
		gathered = Math.min(1, gathered + dt / GATHERS['mending-light']);
		seen.gathers('mending-light', hand, now);
		if (gathered < 1) return;
		spends(COSTS['mending-light']);
		life.heal(spelldb['mending-light'].power * power('mending-light'));
		seen.mends();
		lets('mending-light');
		hands.holding = false;
		gathered = -1;
	}

	let flicked: typeof hands.move = null;
	/** Raises the wand to loose what is in it. */
	function flick(): void {
		if (pack.staff !== WAND || game.rides || game.rolls || life.dead !== null) return;
		if (game.rests[WANDS]) return;
		const no = hinders(WANDS);
		if (no) return void pack.news.push(words(no));
		hands.start('flick');
		if (hands.move?.name === 'flick') flicked = hands.move;
	}

	/** Has the wand loose once it has come up, or what it looses would come from wherever the hand hung. */
	function flicks(): void {
		if (!flicked) return;
		if (hands.move !== flicked || pack.staff !== WAND) return void (flicked = null);
		if (flicked.t < UP) return;
		flicked = null;
		looses(WANDS, 1, by(WANDS, tip()));
		done = { of: WANDS, left: LINGERS };
		rod.flares();
		wears(game, SWORD, USES.shot);
	}

	let flung: typeof hands.move = null;
	/** Throws a fire flask once the hand has come up with it. */
	function flings(): void {
		if (game.flings && free(game) && pack.count(FLASK)) {
			hands.start('flick');
			if (hands.move?.name === 'flick') flung = hands.move;
		}
		game.flings = false;
		if (!flung) return;
		if (hands.move !== flung) return void (flung = null);
		if (flung.t < UP) return;
		flung = null;
		if (!pack.take(FLASK)) return;
		const from = palm();
		strong = 1;
		seen.lobs(from, aim(from).add(new Vector3(0, 0.12, 0)));
	}

	return (dt, now) => {
		if (!written(game.spell) && game.spell !== 'blood-spike') seen.lay(feet);
		if (dt) {
			for (const s of SPELLS) if (game.rests[s]) game.rests[s] = Math.max(0, game.rests[s] - dt);
			held.update(dt);
			life.fades(dt);
			if (done && (done.left -= dt) <= 0) done = null;
			if (tires) wears(game, SWORD, USES.cast);
			tires = false;
			read();
			if (game.flicks) flick();
			game.flicks = false;
			flicks();
			flings();
			early(now);
			cast(dt, now);
			const landed = seen.flies(dt);
			if (landed) lands(landed);
			for (const { does } of opens.values()) does.update?.(dt, now);
		}
		const much = Math.max(0, gathered);
		circle.show(dt, game.spell, much, feet);
		blots(now);
		const high = renderer.getRenderTarget()?.height ?? canvas.height;
		const from = by(game.spell);
		const shines = [seen.show(dt, now, high, game.spell, much, from.hand), ...[...opens].map(([s, { look }]) => look.show(dt, now, from, s === game.spell ? much : 0, high))].reduce((a, b) => (b && (!a || b.much > a.much) ? b : a), null);
		if (shines) {
			const { at, reach, tint, much } = shines;
			shared.uLamps.value[SPELL].set(at.x, at.y, at.z, reach);
			shared.uLampColors.value[SPELL].set(...tint).multiplyScalar(much);
		}
		const blood = draw.calling ? Math.min(1, draw.volume / FULL) : 0;
		game.gathered = game.spell === 'blood-spike' ? blood : game.spell !== 'fireball' && ((seen.finished ?? 1) < TELLS || done) ? 1 : much;
	};
}
