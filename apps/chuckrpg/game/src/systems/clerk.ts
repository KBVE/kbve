import { AnimationMixer, Mesh, Quaternion, Vector3 } from 'three';
import { Coat } from '../blood';
import { CLERK, FARE, SELLS, WAGES, about, ask, cap, coat, paidOn, settled, toward } from '../clerk';
import { stows } from '../craft';
import { SPAN, type Spot } from '../dungeon';
import { part } from '../figures';
import type { Game, System } from '../game';
import { stationOf } from '../lift';
import { cost } from '../machinery';
import { nameFor } from '../pack';
import { levelOf } from '../stairs';
import { seatOf, wicketOf } from '../station';
import { tally } from '../tally';
import { words } from '../words';

/** How far before the counter one can be to speak, and to either side of its middle, how far off one has left, in metres, and how near the middle of the view the window must be, as a cosine. */
const SPEAKS = 1.7;
const ASIDE = 1.1;
const PARTS = 3;
const FACED = 0.75;
/** How far off the clerk is drawn and moves, in metres. */
const SEEN = 26;
/** How far over the head's joint the cap sits, and over the neck's the collar's top, in metres. */
const CROWN = 0.115;
const COLLAR = 0.06;

const here = ({ feet, warren }: Game): Spot | null => warren.shaft && wicketOf(stationOf(warren.shaft, levelOf(Math.floor(feet.x / SPAN))));

/** Whether the player looks in at the clerk's window and could speak: nobody is served in a fight. */
export function served(game: Game): boolean {
	const at = here(game);
	const { feet, me } = game;
	if (!at || game.outside || !game.fray?.calm || game.carries || game.hands.gathers) return false;
	const [dx, dz] = [at.x - feet.x, at.z - feet.z];
	if (Math.abs(dx) > ASIDE || dz < 0 || dz > SPEAKS) return false;
	return (-Math.sin(me.yaw) * dx - Math.cos(me.yaw) * dz) / (Math.hypot(dx, dz) || 1) > FACED;
}

/** Someone at the window of every lift, who takes the fare. It is one figure, which is wherever the player could see it. */
export function clerk(game: Game): System {
	const { desk, feet, figures, pack, stage, stuff, warren } = game;
	const figure = figures.copy('body', new Coat(), undefined, figures.shapes.skeleton.skin);
	part(figure, 'body').geometry = figures.shapes.skeleton.body;
	const mixer = new AnimationMixer(figure);
	mixer.clipAction(figures.clip('idle')).play();
	const [neck, head] = ['neck_01', 'head'].map((name) => figure.getObjectByName(name)!);
	const [hat, dress] = [new Mesh(cap(), stuff), new Mesh(coat(), stuff)];
	const all = [figure, hat, dress];
	stage.world.add(...all);
	const [up, way, at] = [new Quaternion(), new Quaternion(), new Vector3()];
	let turned = 0;

	const says = (paid: boolean, line?: string) => void (desk.talk = ask(paid, pack.count('coin'), game.owed, line));

	function talk(level: number): void {
		const { asks, answers } = desk;
		[desk.asks, desk.answers] = [false, null];
		const window = here(game)!;
		const paid = settled(warren.worked, level);
		if (desk.talk) {
			if (asks || !game.fray?.calm || game.life.dead !== null || Math.hypot(window.x - feet.x, window.z - feet.z) > PARTS) desk.talk = null;
			else if (answers === 1 && !paid && pack.pay(FARE)) {
				warren.worked.add(paidOn(level));
				says(true, words('talk.clerk.thanks'));
			} else if (answers && SELLS[answers]) {
				const ref = SELLS[answers];
				const bought = tally.deed('bought', CLERK, () => {
					const paid = pack.pay(cost(ref));
					if (paid) stows(pack, [{ ref, count: 1 }]);
					return paid;
				});
				says(paid, words(bought ? 'talk.clerk.sold' : 'talk.clerk.short', { item: nameFor(ref), count: cost(ref) }));
			} else if (answers === WAGES && game.owed) {
				stows(pack, [{ ref: 'coin', count: game.owed }]);
				game.owed = 0;
				says(paid, words('talk.clerk.paid'));
			}
		} else if (asks && served(game)) says(paid);
	}

	return (dt) => {
		const { shaft } = warren;
		const level = levelOf(Math.floor(feet.x / SPAN));
		const seat = shaft && seatOf(stationOf(shaft, level));
		const near = !!seat && Math.hypot(seat.x - feet.x, seat.z - feet.z) < SEEN;
		for (const o of all) o.visible = near;
		if (!near) {
			[desk.talk, desk.asks, desk.answers] = [null, false, null];
			return;
		}
		talk(level);
		mixer.update(dt);
		figure.position.set(seat.x, 0, seat.z);
		figure.rotation.y = Math.PI;
		const wants = Math.hypot(seat.x - feet.x, seat.z - feet.z) < 7 ? toward(seat, feet) : 0;
		turned += (wants - turned) * (1 - Math.exp(-dt * 4));
		for (const bone of [neck, head]) {
			bone.parent!.updateWorldMatrix(true, false);
			bone.parent!.getWorldQuaternion(up);
			bone.quaternion.premultiply(up.clone().invert().multiply(about(turned / 2, way)).multiply(up));
		}
		head.updateWorldMatrix(true, false);
		hat.position.copy(head.getWorldPosition(at)).y += CROWN;
		hat.quaternion.copy(about(Math.PI + turned, way));
		dress.position.copy(neck.getWorldPosition(at)).y += COLLAR;
		dress.rotation.y = Math.PI;
	};
}
