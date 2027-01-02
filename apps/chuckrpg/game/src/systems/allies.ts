import { addComponent } from 'bitecs';
import { Vector3 } from 'three';
import { GEAR, HURTS, GATHERS, arrayed, ask, bag, calledBy, cures, held, mends, said, strips, type Answer } from '../ally';
import { toggle } from '../menu';
import type { Arrow } from '../arrows';
import { Body, Bulk, Carries, Enemy, Side, bodies, seen, type Game, type System } from '../game';
import type { Item } from '../loot';
import { ARROW, BROKEN, TORCH, own, type Pack, type Ref, type Some } from '../pack';
import { THRALL, called, equip, falls, home } from './foes';
import { lets } from './loot';
import { sourced } from '../sources';
import { lays, takes, tally } from '../tally';
import { words } from '../words';

/** How near an ally must be to be spoken to, how far off they have been left, in metres, and how near the middle of the view they must be, as a cosine. */
const SPEAKS = 2.3;
const PARTS = 3.4;
const FACED = 0.9;
/** How long after they were refused or not heard they ask again, and how long it takes them to see to a wound of their own, in seconds. */
const AGAIN = 60;
const TENDS = 2.5;
/** How long a hand is held out, in seconds, and how high up, in metres. */
const REACHES = 0.7;
const PALM = 1.15;
/** How long things lie before an ally goes for them, in seconds. */
const LEFT = 3;

/** Those who stay with the player: whoever only came to a call has nothing to say, and would carry off what they were given. */
const standing = (game: Game) => bodies(game).filter((e) => Side[e] === 'ally' && !Enemy[e].fallen && !called(e));
export const bagOf = (game: Game, e: number): Pack => bag(game.pack.kept, home(e));

/** The ally the player looks at and could speak to: nobody talks in a fight. */
export function spoken(game: Game): number | null {
	if (!game.fray?.calm || game.carries || game.hands.gathers || game.rides) return null;
	const { camera } = game.stage;
	const look = camera.getWorldDirection(new Vector3());
	const flat = look.clone().setY(0).normalize();
	const to = ({ x, z }: { x: number; z: number }) => new Vector3(x, camera.position.y, z).sub(camera.position);
	// Beside a horse, whichever of them is looked at more squarely.
	const least = game.steed && game.saddle ? Math.max(FACED, to(Bulk[game.saddle.e].at).normalize().dot(flat)) : FACED;
	return standing(game).find((e) => {
		const way = to(Enemy[e].at);
		return !game.astride.has(e) && way.length() < SPEAKS && way.normalize().dot(flat) > least && look.y > -0.75 && seen(game, Enemy[e].middle);
	}) ?? null;
}

/** What lies about that an ally may go for: where it is, and what it is. */
export function gatherable({ arrows, drops, ground, lying }: Game): { at: Vector3; hangs?: Vector3; of: Arrow | Item }[] {
	/** What another player laid is for the player to take. */
	const theirs = ({ of }: Arrow | Item) => !of || (lying.mine(of) && lying.open(of) && !of.refused);
	const low = ({ x, y, z }: Vector3) => new Vector3(x, ground.ground({ x, z }, 0, y + 0.05), z);
	return [
		...arrows.list.filter((a) => a.age > LEFT && theirs(a) && arrows.frees(a) && (a.held || a.body!.still)).map((of) => {
			const at = arrows.middle(of);
			const floor = low(at);
			return { at: floor, of, ...(at.y - floor.y > 0.6 && { hangs: at }) };
		}),
		...drops.items.filter((i) => i.lying && !i.barred && theirs(i) && !i.left && i.age > LEFT && GATHERS.includes(i.ref)).map((of) => ({ at: low(of.at), of })),
	];
}

const refOf = (of: Arrow | Item): Ref => ('ref' in of ? of.ref : of.broken ? BROKEN : ARROW);

/** Whether an ally has room for it. */
export const fits = (game: Game, e: number, of: Arrow | Item): boolean => Side[e] === 'ally' && !called(e) && bagOf(game, e).fits(refOf(of));

export function gather(game: Game, e: number, of: Arrow | Item): void {
	const ref = refOf(of);
	const lies = 'ref' in of ? !of.barred && game.drops.items.includes(of) : game.arrows.list.includes(of);
	if (!lies || !fits(game, e, of)) return;
	const [from, { print, wear, sigil }] = 'ref' in of ? [of.from, of] : [undefined, {} as Item];
	const adds = (count: number) => bagOf(game, e).add(ref, count, print, wear, sigil);
	const many = 'ref' in of ? of.count : 1;
	const left = of.of ? game.lying.near(of.of, Enemy[e].at) ? game.lying.take(of.of, adds, home(e)) : null : takes(from ? sourced(from, game.warren.seed) : null, () => adds(many), from?.by, of.pile);
	if ('ref' in of && left) Object.assign(of, { count: left, left: true });
	if (left !== 0) return;
	if ('ref' in of) game.drops.take(of);
	else game.arrows.take(of);
}

/** Has allies, wherever the player is, see to their wounds with what they have, ask for what they have not, and speak with the player. */
export function allies(game: Game): System {
	const { feet, pack, speaks } = game;
	/** What each has on their mind: how long until they ask again, how long they have been at a wound, and how much they carried when last it was told. */
	const minds = new Map<string, { asks: number; tends: number; had: number; quiet: number }>();
	let on: { e: number; answers: Answer[] } | null = null;
	let gives: { e: number; t: number } | null = null;
	const reach = (e: number) => (gives = { e, t: 0 });

	function listen(e: number): void {
		const { hurt, spare } = Enemy[e];
		const { talk, answers } = ask({ hurt, free: spare === 'free', woken: home(e) === THRALL, name: calledBy(home(e)) }, bagOf(game, e), pack);
		on = { e, answers };
		speaks.talk = talk;
	}

	function answer(e: number, to: Answer): void {
		const ally = Enemy[e];
		if (to === 'trade') {
			[on, speaks.talk] = [null, null];
			const worn = arrayed(pack.kept, home(e));
			const slots = GEAR.map((on, i) => ({ on, name: words(`pack.slots.${on}`), pack: worn[i] }));
			return toggle(game, { pack: bagOf(game, e), name: home(e) === THRALL ? words('names.thrall') : calledBy(home(e)), e, slots, after: () => Body[e] && equip(game, e) });
		} else if (to === 'torch') {
			if (!lays(() => pack.take(TORCH))) return;
			game.brands.give(game.brands.toss(ally.at.clone().setY(ally.at.y + PALM), new Vector3(0, 1, 0), new Vector3()), ally);
		} else if (pack.take(to.gives)) ally.heal(mends(to.gives));
		reach(e);
		listen(e);
	}

	function talk(): void {
		const { asks, answers } = speaks;
		[speaks.asks, speaks.answers] = [false, null];
		// Going through a doorway ends it.
		if (!speaks.talk) on = null;
		if (on) {
			const ally = Enemy[on.e];
			const to = answers && on.answers[answers - 1];
			if (asks || !ally || ally.fallen || game.rides || !game.fray?.calm || Math.hypot(ally.at.x - feet.x, ally.at.z - feet.z) > PARTS || game.life.dead !== null) [on, speaks.talk] = [null, null];
			else if (to) answer(on.e, to);
		} else if (asks) {
			const e = spoken(game);
			if (e !== null) listen(e);
		}
		if (on) Enemy[on.e].face(new Vector3(feet.x, feet.y, feet.z));
	}

	function fend(dt: number, e: number): void {
		const [ally, id] = [Enemy[e], home(e)];
		const mind = minds.get(id) ?? { asks: 4, tends: 0, had: held(bagOf(game, e)).reduce((n, { count }) => n + count, 0), quiet: 0 };
		minds.set(id, mind);
		const theirs = bagOf(game, e);
		mind.asks -= dt;
		const [cure] = cures(theirs).slice(-1);
		mind.tends = ally.hurt >= HURTS && cure ? mind.tends + dt : 0;
		if (mind.tends > TENDS && tally.deed('used', '', () => theirs.take(cure))) {
			ally.heal(mends(cure));
			pack.news.push(words('news.ally_uses', { some: said({ ref: cure, count: 1 }) }));
		}
		const has = held(theirs).reduce((n, { count }) => n + count, 0);
		mind.quiet = has === mind.had ? 0 : mind.quiet + dt;
		if (has < mind.had) mind.had = has;
		else if (mind.quiet > LEFT * 2) {
			pack.news.push(words('news.ally_gathered', { count: has - mind.had }));
			mind.had = has;
		}
		if (ally.hurt < HURTS || cure || mind.asks > 0 || on?.e === e) return;
		mind.asks = AGAIN;
		pack.news.push(words('news.ally_hurt'));
	}

	return (dt) => {
		// Whoever falls has all of theirs on their body, and what will not go there about it.
		for (const e of bodies(game)) {
			if (!falls(e) || Carries[e]) continue;
			addComponent(game.ecs, e, Carries);
			const pile = tally.calls();
			lays(() => {
				Carries[e] = Object.assign(strips(pack.kept, home(e)), { pile });
			}, pile);
			const { placed } = bagOf(game, e).grid;
			const over = placed.map(({ item }): Some => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));
			if (over.length) lets(game, over, () => void (placed.length = 0), Enemy[e].at, Enemy[e].at.y + 0.6);
			pack.news.push(words('news.ally_falls', { name: home(e) === THRALL ? words('names.thrall') : calledBy(home(e)) }));
		}
		talk();
		if (game.fray?.calm) for (const e of standing(game)) fend(dt, e);
		if (!gives) return;
		gives.t += dt / REACHES;
		const ally = Enemy[gives.e];
		if (!ally || ally.fallen || gives.t >= 1) return void (gives = null);
		ally.grab(new Vector3(feet.x, feet.y + PALM, feet.z), Math.sin(Math.PI * gives.t));
	};
}
