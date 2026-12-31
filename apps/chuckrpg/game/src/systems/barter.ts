import { Vector3 } from 'three';
import { seen, type Game } from '../game';
import { hanging } from './torch';

/** How near another player must be to be traded with, how far beside them may be looked, in metres, and how high their middle is. */
const REACHES = 6;
const BESIDE = 0.6;
const CHEST = 1.2;

type Fellow = Game['others'][number];

/** The other player whom the player looks at and could trade with: nobody trades in a fight. */
export function partner(game: Game): Fellow | null {
	const { barter, feet, hands } = game;
	if (!barter || !game.fray?.calm || game.carries || hands.gathers || hands.works || game.rides || (game.outside && game.steed) || hanging(game)) return null;
	const { camera } = game.stage;
	const look = camera.getWorldDirection(new Vector3());
	const flat = look.clone().setY(0).normalize();
	let [best, least]: [Fellow | null, number] = [null, BESIDE];
	for (const one of game.others) {
		if (one.dead || Math.hypot(one.x - feet.x, one.y - feet.y, one.z - feet.z) > REACHES) continue;
		const way = new Vector3(one.x - camera.position.x, 0, one.z - camera.position.z);
		const off = Math.abs(way.x * flat.z - way.z * flat.x);
		if (way.dot(flat) <= 0 || off >= least || look.y < -0.75 || !seen(game, new Vector3(one.x, one.y + CHEST, one.z), true)) continue;
		[best, least] = [one, off];
	}
	return best;
}

/** Asks whoever is looked at to trade. Returns whether there is anyone. */
export function proposes(game: Game): boolean {
	const one = partner(game);
	if (one) game.barter!.ask(one.id, one.name);
	return one !== null;
}
