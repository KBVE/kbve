import { Vector3, type Scene } from 'three';
import type { Pose } from '../arms';
import type { Game, System } from '../game';
import type { Ref } from '../pack';
import { Flown, isKite } from '../kite';
import { blend, type Aim } from '../moves';
import { top } from '../roofs';
import { ground, HAMLET, indoors } from '../valley';
import { words } from '../words';
import { RISES, fist, full } from './grip';

/** The fist that has the string, up before the shoulder, and drawn back to tug at it. */
const HOLDS: Pose = { at: [0.2, -0.1, -0.42], point: [-0.3, 0.75, -0.6], palm: [-0.9, -0.1, 0.4], curl: 0.95 };
const TUGS: Pose = { at: [0.27, -0.2, -0.24], point: [-0.25, 0.85, -0.35], palm: [-0.9, -0.1, 0.4], curl: 1 };
/** How fast the hand goes back and forth between them. */
const DRAWS = 9;

/** The player's kite: while it is in their left hand it goes up on its string wherever it can, and comes in where it cannot. */
export function kites(game: Game, scene: Scene): System {
	const { feet, hands, pack, stage } = game;
	let drawn = 0;
	const mine = { aim: (): Aim => blend(hands.left.aim(HOLDS), hands.left.aim(TUGS), drawn), out: 0 };
	const hand = new Vector3();
	let up: Flown | null = null;
	let told: Ref | null = null;
	const roofed = () => HAMLET.some((_, i) => indoors(i, feet.x, feet.z));
	/** What keeps them from flying it, if anything. */
	const bars = () => (!game.outside || game.rides || roofed() ? 'sky' : full(game) || game.carries ? 'hand' : null);
	/** The one that was in hand last, so that it is told once why it does not fly. */
	let known = pack.kite;

	return (dt, now) => {
		const ref = pack.kite;
		const why = ref && bars();
		game.flies = game.life.dead !== null || why ? null : ref;
		if (why && known !== ref) pack.news.push(why === 'sky' ? words('news.kite_sky') : words('news.kite_hand'));
		known = ref;
		if (!game.outside) {
			up?.dispose();
			up = null;
		}
		const flies = game.flies && isKite(game.flies) ? game.flies : null;
		mine.out = Math.min(1, Math.max(0, mine.out + (flies || up ? dt : -dt) / RISES));
		if (mine.out && (!hands.touch || hands.touch === mine)) hands.touch = mine;
		else if (hands.touch === mine) hands.touch = null;
		const tugs = !!up && game.keys.has('Block');
		drawn += ((tugs ? 1 : 0) - drawn) * (1 - Math.exp(-dt * DRAWS));
		fist(game, hand);
		if (flies && !up && mine.out >= 1) {
			up = new Flown(flies, game.arrows.mesh.material);
			scene.add(up.group);
			if (told !== flies) pack.news.push(words('news.kite_flies'));
			told = flies;
		}
		if (!up) return;
		[up.string, up.tugs] = [game.string, tugs];
		if (up.update(dt, now, hand, game.wind.blows, ground(up.at), stage.camera.position, up.ref !== flies, top)) return;
		up.dispose();
		up = null;
	};
}
