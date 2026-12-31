import { FEE, FIGHTS, offer, soon, waits } from '../altar';
import { Enemy, Side, bodies, type Game, type System } from '../game';
import { saves } from '../roster';
import { tally } from '../tally';
import { words } from '../words';

/** How far off the altar one has left it, in metres. */
const PARTS = 3;

/** Whether an altar would take the player out as they are. */
export const leaves = ({ carries, fray, hands, led, life, outside, realm, rolls }: Pick<Game, 'carries' | 'fray' | 'hands' | 'led' | 'life' | 'outside' | 'realm' | 'rolls'>): boolean =>
	!outside && !realm.in && life.dead === null && !!fray?.calm && !carries && !hands.gathers && !led && !rolls;

/** Whether the player is to be taken out now, and has paid for it. Asked once a frame, of the living. */
export function taken(game: Game): boolean {
	const { altar, pack } = game;
	const { due } = tally;
	if (altar.opens) {
		altar.opens = false;
		return leaves(game) && pack.pay(FEE);
	}
	const { lets } = due;
	if (lets === null) return false;
	if (lets && game.outside) {
		due.owes();
		pack.news.push(words('talk.altar.kept'));
		saves(game);
		return false;
	}
	due.clears();
	if (!lets) {
		altar.talk = null;
		pack.news.push(words(game.outside ? 'talk.altar.left' : 'talk.altar.refuses'));
	}
	return lets;
}

/** An altar heals whoever prays at it and those who stand with them, once, and always saves the game. Then it offers the way out. */
export function shrine(game: Game): System {
	const { altar, feet, life, pack, warren } = game;
	const { due } = tally;
	let by = { x: 0, z: 0 };
	let health = life.now;
	let rested = true;
	game.keeps.push((save) => {
		if (due.paid) save.leaves = { ...due.paid, ...(due.owed && { owed: true }) };
	});

	/** Says what there is to say of the way out to them as they are. */
	function says(): void {
		rested = altar.fought >= FIGHTS;
		altar.talk = due.paid && !due.owed ? waits() : rested ? offer(pack.count('coin'), due.owed) : soon();
	}

	/** Whoever has a line pays by the zone's leave, and is taken out when they have it. */
	function pays(): void {
		if (due.owed) [due.owed, due.lets] = [false, true];
		else if (pack.count('coin') < FEE) says();
		else if (!tally.tells) altar.opens = true;
		else if (tally.leaves()) {
			says();
			saves(game);
		}
	}

	function hears(): void {
		const { answers, asks } = altar;
		[altar.answers, altar.asks] = [null, false];
		if (!altar.talk) return;
		if (asks || !leaves(game) || Math.hypot(feet.x - by.x, feet.z - by.z) > PARTS) altar.talk = null;
		else if (rested !== altar.fought >= FIGHTS) says();
		else if (answers === 1 && altar.talk.choices.some(([key]) => key === '1')) pays();
	}

	return (dt) => {
		altar.fought = life.now < health ? 0 : altar.fought + dt;
		health = life.now;
		hears();
		const at = game.prays;
		game.prays = null;
		if (!at || life.dead !== null) return;
		if (warren.burns({ altar: at.id })) {
			const own = life.heal(life.most);
			const theirs = bodies(game).filter((e) => Side[e] === 'ally' && Enemy[e].heal()).length > 0;
			if (own || theirs) warren.spend(at);
			pack.news.push(words(own && theirs ? 'news.healed_all' : own ? 'news.healed' : theirs ? 'news.healed_allies' : 'news.unhurt'));
		}
		game.calls = at;
		warren.start = { x: feet.x, z: feet.z };
		pack.news.push(saves(game));
		if (!leaves(game)) return;
		by = { x: at.x, z: at.z };
		says();
	};
}
