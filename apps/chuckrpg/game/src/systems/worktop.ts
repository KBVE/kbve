import { Matrix4, Quaternion, Vector3, type Object3D } from 'three';
import type { Triple } from '../arms';
import { faced, stations, type Bench, type Station } from '../benches';
import { along, asked, calm, free, list, pays, recipes, spends, trade, wants, type Trade } from '../craft';
import { Course } from '../course';
import type { Game } from '../game';
import { DRAWS, HIP, SHEATHES, wielding, type Aim } from '../moves';
import { nameFor, type Ref } from '../pack';
import { professiondb } from '../rows';
import type { Action, Skill } from '../skill';
import { walled } from '../things';
import { trinket } from '../trinkets';
import { HAMLET } from '../valley';
import { spotless, type Work } from '../work';
import { gloss, words, type Word } from '../words';
import { Thing } from './things';

/** How near the eye a bench has to be to be worked at, and how far from it the player can go before the work is left, in metres. */
const REACH = 2.75;
const LEAVES = 3;
/** How far off a bench is drawn, in metres. */
const SEEN = 30;
/** How long the hand takes to come to the work, how long what is made is looked at, and how long the hand takes back, in seconds. */
const TAKES = { ready: 0.35, looks: 0.9, back: 0.25 };
/** Where the work is best had, ahead of the eye and below it, and the most the player leans and stoops for that, in metres. */
const STANCE: Record<Bench, { ahead: number; down: number; leans: number; sinks: number }> = {
	hearth: { ahead: 0.95, down: 0.85, leans: 0.8, sinks: 0.55 },
	quern: { ahead: 0.47, down: 0.42, leans: 0.7, sinks: 0.3 },
	physick: { ahead: 0.56, down: 0.4, leans: 0.8, sinks: 0.4 },
};
/** How far over the foot of what is worked at the eyes go to, in metres. */
const LOOKS: Record<Bench, number> = { hearth: -0.12, quern: -0.08, physick: 0 };
const SETTLES = 8;
/** How far the view turns to go from one side of the work to the other, in radians. */
const ACROSS = 0.8;
/** How many can be chosen of at once, which leaves a key for the rest. */
const PAGE = 8;

export interface Job<W> {
	station: Station;
	a: Action;
	work: W;
	/** Whether the hand is at it, and whether it is done with and being looked at. */
	ready: boolean;
	made: boolean;
	trade: Trade;
}

/** What a profession shows of its work. */
export interface Shows<W> {
	begin(job: Job<W>): void;
	/** Where the hand is, asked for as it moves. */
	aim(job: Job<W>): Aim;
	/** Once a frame while there is a job, with what came of it. */
	show(job: Job<W>, dt: number, now: number, beat: string | null): void;
	end(): void;
}

interface Bent<W> {
	skill: Skill;
	kinds: readonly Bench[];
	/** What can be made at one; the rest is left to what the rows say. */
	more?: (at: Bench) => Action[];
	makes(a: Action, level: number): W;
	/** What E would do, what is said over the choice, and what each key does at work. */
	prompt: Record<string, Word>;
	line: Word;
	says(job: Job<W>): [key: string, what: string][];
	told: Partial<Record<string, Word>>;
	lost: Word;
	shows: Shows<W>;
}

/** The hand closed on something whose foot is at `at` and which points along `way`, its knuckles as near `point` as they can be, all in the camera's space. */
export function closed(game: Game, at: Vector3, way: Vector3, point: Triple): Aim {
	const { right } = game.hands;
	const aim: Aim = right.aim(wielding([0, 0, 0], way.toArray() as Triple, point));
	aim.at.copy(right.wristFor(at, aim.turn));
	return aim;
}

const [basis, turn, back] = [new Matrix4(), new Quaternion(), new Quaternion()];
const [axis, over, aside, held] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
/** Points a tool's +Y from the fist to `to`, in the camera's space, its +Z as near the sky as that allows: a wrist does not bend so far. Returns how far off that is. */
export function points(game: Game, tool: Object3D, to: Vector3): number {
	const { grip } = game.hands.right;
	grip.getWorldPosition(held);
	const far = axis.copy(to).sub(held).length();
	axis.divideScalar(far || 1);
	over.set(0, 1, 0).applyQuaternion(back.copy(game.stage.camera.quaternion).invert());
	over.addScaledVector(axis, -over.dot(axis)).normalize();
	aside.crossVectors(axis, over);
	turn.setFromRotationMatrix(basis.makeBasis(aside, axis, over));
	tool.quaternion.copy(grip.getWorldQuaternion(back).invert().multiply(turn));
	return far;
}

/** Work at a bench: choosing what to make, coming to it, leaving it, and what is given for it. */
export function bench<W extends Work>(game: Game, { skill, kinds, more, makes, prompt, line, says, told, lost, shows }: Bent<W>): { run(dt: number, now: number): void; near(at: Vector3): boolean } {
	const { feet, hands, me, pack, shield, skills, stage } = game;
	const { camera } = stage;
	const { right } = hands;
	const mine = trade();
	game.trades.push(mine);
	const all = stations().filter((s) => kinds.includes(s.kind));
	const look = new Vector3();
	let asks: { station: Station; page: number } | null = null;
	let job: (Job<W> & { course: Course | null; leaving: boolean; drawn: boolean }) | null = null;
	const stance = { leans: 0, sinks: 0 };
	const hand = { aim: (): Aim => job!.course?.aim ?? shows.aim(job!), out: 0 };

	const facilities = (kind: Bench): string[] => (kind === 'hearth' ? ['hearth', 'oven'] : kind === 'quern' ? ['grindstone'] : ['physick-table']);
	const things = ({ kind }: Station): Action[] => [...facilities(kind).flatMap((f) => recipes(skill, f)).sort((a, b) => a.required_level - b.required_level), ...(more?.(kind) ?? [])];
	const far = ({ at }: Station) => Math.hypot(at.x - feet.x, at.z - feet.z);

	function offer(said = words(line)): void {
		const { page, station } = asks!;
		const [level, there] = [skills.level(skill), things(station)];
		const some = there.length > PAGE + 1 ? there.slice(page * PAGE, (page + 1) * PAGE) : there;
		const name = gloss(professiondb[skill].name);
		mine.talk = {
			name: `${name} ${level} (${along(skills, skill, level)}%)`,
			line: there.length ? said : words('talk.bench.none'),
			choices: [
				...some.map((a, k): [string, string] => {
					const what = nameFor(a.outputs![0].item_ref) + (a.outputs![0].quantity > 1 ? ` x${a.outputs![0].quantity}` : '');
					return [String(k + 1), level < a.required_level ? words('talk.bench.low', { what, skill: name, level: a.required_level }) : words('talk.smith.takes', { what, list: list(a.inputs!.map((i) => ({ ref: i.item_ref, count: i.quantity }))) })];
				}),
				...(some.length < there.length ? [['9', words('talk.smith.more')] as [string, string]] : []),
				['E', words('talk.leave')],
			],
		};
	}

	function choose(n: number): void {
		const { page, station } = asks!;
		const there = things(station);
		const turns = there.length > PAGE + 1;
		if (turns && n === PAGE) {
			asks!.page = (page + 1) % Math.ceil(there.length / PAGE);
			return offer();
		}
		const a = there[turns ? page * PAGE + n : n];
		if (!a) return;
		const level = skills.level(skill);
		if (level < a.required_level) return offer(words('talk.bench.too_low', { skill: gloss(professiondb[skill].name), level: a.required_level }));
		const short = wants(a, (ref: Ref) => pack.count(ref));
		if (short.length) return offer(words('talk.smith.short', { list: list(short) }));
		asks = mine.talk = null;
		begin(station, a, level);
	}

	function begin(station: Station, a: Action, level: number): void {
		game.blocking = false;
		const drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		job = { station, a, work: makes(a, level), trade: mine, ready: false, made: false, leaving: false, drawn, course: null };
		const now = job;
		job.course = new Course([
			...(drawn ? [{ long: SHEATHES, to: () => right.aim(HIP), does: () => void ((shield.sheathed = true), shows.begin(now)) }] : []),
			{ long: TAKES.ready, to: () => shows.aim(now), does: () => void (now.ready = true) },
		]);
		if (!drawn) shows.begin(now);
		hands.works = hand;
		mine.holds = false;
	}

	function leave(): void {
		if (!job || job.leaving) return;
		[job.leaving, job.ready] = [true, false];
		const was = hand.aim();
		shows.end();
		const back = job.drawn && pack.sword;
		job.course = new Course([{ long: 0, to: () => was }, ...(back ? [{ long: TAKES.back, to: () => right.aim(HIP), does: () => void (shield.sheathed = false) }, { long: DRAWS }] : [{ long: TAKES.back }])]);
	}

	function done(): void {
		const { a, work } = job!;
		[job!.ready, job!.made] = [false, true];
		if (!spends(pack, a)) pack.news.push(words('news.smith_short'));
		else if (work.lost) pack.news.push(words(lost));
		else {
			if (spotless(work) && a.xp_reward) pack.news.push(words('news.bench_spotless'));
			pays(game, skill, a, spotless(work));
		}
		job!.course = new Course([{ long: 0, to: () => shows.aim(job!) }, { long: TAKES.looks, to: () => shows.aim(job!), does: leave }]);
	}

	/** Turns the player to their work as they come to it. */
	function faces({ at, kind }: Station, dt: number): void {
		const [dx, dz] = [camera.position.x - at.x, camera.position.z - at.z];
		const k = 1 - Math.exp(-dt * SETTLES);
		const turn = Math.atan2(dx, dz) - me.yaw;
		me.yaw += Math.atan2(Math.sin(turn), Math.cos(turn)) * k;
		me.pitch += (Math.atan2(at.y + LOOKS[kind] - camera.position.y, Math.hypot(dx, dz)) - me.pitch) * k;
	}

	const across = ({ at }: Station): number => {
		const turn = Math.atan2(camera.position.x - at.x, camera.position.z - at.z) - me.yaw;
		return 0.5 + Math.atan2(Math.sin(turn), Math.cos(turn)) / ACROSS;
	};

	function run(dt: number, now: number): void {
		const keys = asked(mine);
		camera.getWorldDirection(look);
		const up = calm(game);
		const on = up && !job ? faced(all, camera.position, look, REACH) : null;
		// What can be taken goes first, as the chicken off a spit.
		const taken = game.thing !== null && Thing[game.thing] && (Thing[game.thing].placed || trinket(Thing[game.thing].parts[0].item.name).ref);
		const station = on && !taken && !walled(HAMLET[on.house].walls, camera.position, on.at) ? on : null;
		mine.at = station !== null;
		if (asks) {
			if (keys.asks || !free(game) || far(asks.station) > LEAVES) asks = mine.talk = null;
			else if (keys.answers) choose(keys.answers - 1);
		} else if (keys.asks && station && free(game)) {
			asks = { station, page: 0 };
			offer();
		}
		let beat: string | null = null;
		if (job && !job.leaving) {
			if (!job.ready && !job.made) faces(job.station, dt);
			if (keys.asks && !job.made && job.ready) leave();
			else if (game.life.dead !== null || game.rides || far(job.station) > LEAVES) leave();
			else if (job.ready && dt) {
				beat = job.work.step(dt, { ...keys, across: across(job.station) });
				const says = beat && told[beat];
				if (says) pack.news.push(words(says));
				if (job.work.finished || job.work.lost) done();
			}
		}
		if (job || stance.leans || stance.sinks) {
			const over = job && !job.leaving ? job.station : null;
			const to = over && STANCE[over.kind];
			const k = 1 - Math.exp(-dt * SETTLES);
			const settle = (is: number, want: number) => (!job && is < 0.005 ? 0 : is + (want - is) * k);
			stance.leans = settle(stance.leans, over && to ? Math.max(0, Math.min(to.leans, far(over) - to.ahead)) : 0);
			stance.sinks = settle(stance.sinks, over && to ? Math.max(0, Math.min(to.sinks, camera.position.y + stance.sinks - over.at.y - to.down)) : 0);
			[game.leans, game.sink] = [stance.leans, stance.sinks];
		}
		if (job) {
			const { course } = job;
			const going = course?.go(dt) ?? false;
			hand.out = going ? course!.out : 1;
			// A step may have set the hand on another course.
			if (!going && job.course === course) {
				job.course = null;
				if (job.leaving) {
					if (hands.works === hand) hands.works = null;
					job = null;
				}
			}
		}
		if (job && !job.leaving) shows.show(job, dt, now, beat);
		mine.out = job !== null;
		mine.gauge = job?.ready ? job.work.gauge : null;
		mine.says = job ? (job.ready ? [...says(job), ['E', words('prompts.smith_leave')]] : []) : station ? [['E', words(prompt[station.kind])]] : [];
	}

	return { run, near: (at) => Math.hypot(at.x - feet.x, at.z - feet.z) < SEEN };
}
