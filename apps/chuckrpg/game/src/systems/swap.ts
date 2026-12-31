import type { Pose } from '../arms';
import { poled } from '../staves';
import { Course } from '../course';
import type { Game, System } from '../game';
import { dress } from '../menu';
import { DRAWS, SHEATHES, type Aim } from '../moves';
import { BOW } from '../pack';

/** Where the bow is slung, over the left shoulder, and the hand there with it. */
const SLUNG: Pose = { at: [0.2, 0.04, -0.04], point: [-0.1, 0.75, 0.65], palm: [-0.95, 0, -0.2], curl: 0.95 };
/** How long each part takes, in seconds: the empty right hand back from the hip, the left up to the shoulder and down again with what it has, and the right to the hip for a sword. */
const TAKES = { free: 0.2, up: 0.3, down: 0.32, hip: 0.2 };

/** R puts away what is in hand and takes the next there is: the sword from the hip, the bow from over the left shoulder, a staff from over the right. */
export function swapping(game: Game): System {
	const { aims, hands, pack, shield } = game;
	const { left, right } = hands;
	let [lefts, rights] = [null, null] as (Course | null)[];
	let wanted = false;
	let sheathing: 'put' | 'draw' | null = null;
	const touch = { aim: (): Aim => lefts?.aim ?? left.aim(SLUNG), out: 0 };
	const works = { aim: (): Aim => rights?.aim ?? right.aim(hands.hip), out: 0 };

	/** The right hand empty to the hip, where the sword is had again, or to the shoulder for a staff, and up with it. */
	const draws = () => new Course([{ long: TAKES.hip, to: () => right.aim(hands.hip), does: () => void (shield.sheathed = false) }, { long: DRAWS }]);

	/** What has just been changed is in the hand's mind before the next frame has seen to it. */
	const hold = () => void (hands.pole = poled(pack.staff));

	/** The right hand puts away what it has, and takes a staff from over the shoulder or a sword from the hip. */
	const trades = () =>
		new Course([
			{
				long: SHEATHES,
				to: () => right.aim(hands.hip),
				does: () => {
					shield.sheathed = true;
					const no = pack.change();
					if (no) pack.news.push(no);
					dress(game);
					hold();
				},
			},
			{ long: TAKES.hip, to: () => right.aim(hands.hip), does: () => void (shield.sheathed = false) },
			{ long: DRAWS },
		]);

	/** The left hand to the shoulder, where the bow is taken or slung, and back. */
	const slings = (taking: boolean) =>
		new Course([
			{
				long: TAKES.up,
				to: () => left.aim(SLUNG),
				does: () => {
					const no = pack.change();
					if (no) {
						pack.news.push(no);
						if (taking && pack.sword) rights = draws();
						game.slung = taking ? null : 'held';
						return;
					}
					dress(game);
					hold();
					if (taking) {
						game.slung = 'held';
						shield.sheathed = false;
					} else {
						game.slung = 'gone';
						if (pack.sword) {
							shield.sheathed = true;
							rights = draws();
						}
					}
				},
			},
			{ long: TAKES.down, does: () => void (game.slung === 'held' && (game.slung = null)) },
		]);

	function begin(): void {
		// A torch in the left hand would go over the shoulder with it.
		if (!pack.other() || (pack.torch && !pack.shield)) {
			const no = pack.change();
			if (no) pack.news.push(no);
			else dress(game);
			return;
		}
		game.blocking = false;
		if (pack.bow) {
			game.slung = 'held';
			lefts = slings(false);
		} else if (pack.other()!.item.item_ref !== BOW) rights = trades();
		else if (pack.sword && hands.armed) rights = new Course([{ long: SHEATHES, to: () => right.aim(hands.hip), does: () => void ((shield.sheathed = true), (lefts = slings(true))) }, { long: TAKES.free }]);
		else lefts = slings(true);
	}

	return (dt) => {
		// On a horse it waits for the hands to let go of the reins.
		wanted = (wanted && !!game.rides) || game.swaps;
		game.swaps = false;
		sheathing = game.sheathes ?? sheathing;
		game.sheathes = null;
		const busy = lefts || rights || hands.move || hands.works || hands.holding || hands.gathers || (hands.touch && hands.touch !== aims.reach) || shield.busy || game.carries || aims.archer.phase !== 'rest' || game.life.dead !== null;
		if (wanted && !busy) {
			wanted = false;
			begin();
		} else if (sheathing && !busy) {
			// X puts the sword to the hip and leaves it there, or draws it again.
			if (sheathing === 'put' && pack.sword && hands.armed) rights = new Course([{ long: SHEATHES, to: () => right.aim(hands.hip), does: () => void (shield.sheathed = true) }, { long: TAKES.free }]);
			else if (sheathing === 'draw' && pack.sword && shield.sheathed) rights = draws();
			sheathing = null;
		}
		for (const [course, mine, hand] of [
			[lefts, touch, 'touch'],
			[rights, works, 'works'],
		] as const) {
			if (!course) continue;
			const going = course.go(dt);
			mine.out = course.out;
			if (going) hands[hand] = mine;
			else {
				if (hands[hand] === mine) hands[hand] = null;
				if (course === lefts) lefts = null;
				else rights = null;
			}
		}
		game.swapping = wanted || !!sheathing || !!lefts || !!rights;
	};
}
