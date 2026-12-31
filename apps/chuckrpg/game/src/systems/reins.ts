import { Vector3 } from 'three';
import type { Game } from '../game';
import type { Seat } from '../legs';
import { DRAWS, HIP, SHEATHES, blend, type Aim } from '../moves';
import { GRASPS, RISES, gripper } from './grip';

/** Beyond how far, as a cosine, the view is turned from the horse's head before the hands let go, and from where they hold on fully. */
const LETS = -0.2;
const HOLDS = 0.5;
const ease = (t: number) => t * t * (3 - 2 * t);

/** The reins in whichever hands the seat says, let go while the rider looks away. A sword in a hand that takes them goes to the hip for the ride. */
export function reins(game: Game): (dt: number, seat: Seat | null) => void {
	const { aims, hands, pack, shield, stage } = game;
	const { barred } = gripper(game);
	let [left, right, shut, put] = [0, 0, 0, 0];
	const at = [new Vector3(), new Vector3()];
	const across = new Vector3();
	const back = new Vector3();
	const ahead = new Vector3();
	const on = (r: boolean): Aim => barred(at[+r], ahead, shut, r, r ? across : back);
	const touch = { aim: () => on(false), out: 0 };
	// A sword already at the hip leaves an empty hand.
	const sword = () => pack.sword !== null && (hands.armed || put > 0);
	const works = { aim: (): Aim => (sword() ? blend(hands.right.aim(hands.hip), on(true), ease(right)) : on(true)), out: 0 };
	const fist = (r: boolean) => {
		const aim = on(r);
		const p = aim.at.clone();
		if (aim.round) p.add(aim.round.at.clone().applyQuaternion(aim.turn));
		return stage.camera.localToWorld(p);
	};
	const toward = (from: number, to: number, dt: number) => from + Math.max(-dt / RISES, Math.min(dt / RISES, to - from));

	return (dt, seat) => {
		if (seat) {
			ahead.set(Math.sin(seat.yaw), 0, Math.cos(seat.yaw));
			across.set(Math.cos(seat.yaw), 0, -Math.sin(seat.yaw));
			back.copy(across).negate();
			seat.reins.forEach((r, i) => at[i].copy(r));
		}
		const view = stage.camera.getWorldDirection(new Vector3()).setY(0).normalize().dot(ahead);
		const most = seat && seat.held >= 1 && !game.swapping ? Math.min(1, Math.max(0, (view - LETS) / (HOLDS - LETS))) : 0;
		// The hand that draws the bow lets go at once.
		const draws = !!pack.bow && (aims.held || aims.fresh || aims.archer.phase !== 'rest');
		if (draws) right = 0;
		const [l, r] = [seat && seat.grip !== 'right' ? most : 0, seat && seat.grip !== 'left' && !draws ? most : 0];
		const sheathes = !!seat && seat.grip !== 'left' && sword() && !game.swapping;
		left = toward(left, l, dt);
		// An empty right hand goes straight to them; one with a sword puts it to the hip first, and draws it again after.
		if (!sword()) [right, put] = [toward(right, r, dt), 0];
		else if (sheathes && put < 1) put = Math.min(1, put + dt / SHEATHES);
		else if (sheathes || right > 0) right = toward(right, sheathes ? r : 0, dt);
		else put = Math.max(0, put - dt / DRAWS);
		if (sword() && sheathes && put >= 1) shield.sheathed = true;
		else if (sword() && !sheathes && put > 0 && !right) shield.sheathed = false;
		shut = Math.min(1, Math.max(0, shut + (Math.max(left, right) > 0.9 ? dt : -dt) / GRASPS));
		touch.out = left;
		works.out = sword() ? put : right;
		if (left) hands.touch ??= touch;
		else if (hands.touch === touch) hands.touch = null;
		if (works.out) hands.works ??= works;
		else if (hands.works === works) hands.works = null;
		if (!seat?.hang) return;
		// Each rein ends in the fist that holds it, where it closes, not where it was reached for.
		const much = [left, sword() ? ease(right) : right];
		const by = (i: number) => (seat.grip === 'both' ? i : seat.grip === 'right' ? 1 : 0);
		seat.hang(seat.reins.map((end, i) => (much[by(i)] > 0 ? end.clone().lerp(fist(by(i) === 1), much[by(i)]) : end.clone())) as [Vector3, Vector3]);
	};
}
