import { addComponent, addEntity, query, removeEntity } from 'bitecs';
import { Group, Mesh, Vector3, type BufferGeometry } from 'three';
import { CELL } from '../dungeon';
import { bars, before, heading, out, route, RUNS, SHOWS, sized, type Fixture } from '../fixture';
import { GIRTH } from '../foe';
import { Enemy, bodies, type Game, type System } from '../game';
import { BOLT, bolt, chain, DRUM, drum, frame, gate, housing, LEVER, LINKS, plate, pulley, rod } from '../ironwork';
import { hands as hand, released } from '../marks';
import type { Aim } from '../moves';
import { DEEP } from '../props';
import { casts } from '../shadow';
import { LED } from '../walker';
import { SIGHT } from '../warren';
import { Reach, full, gripper } from './grip';
import { words } from '../words';

/** How near one must be to be worked, in metres, how far to the side of it, and how near the middle of the view, as a cosine. */
const NEAR = 1.9;
const BESIDE = 0.9;
const FACED = 0.7;
/** How far back from what the hand holds the player stands, and how far to the side of the hand that has it, in metres. */
const BACK = { gate: 0.5, lever: 0.5, winch: 0.6 };
const ASIDE = 0.2;
/** The longest they are on their way there, how long a bolt takes to draw and a lever to go over, about half as long as a gate takes to go up, and how long one that is tried shakes, in seconds. */
const GIVES_UP = 1;
const TAKES = { gate: 0.45, lever: 0.4 };
const RAISES = 1.5;
const SHAKES = 0.45;
/** How many notches a gate goes up by, how often a winch is turned for that, and how many seconds a turn takes. */
const NOTCHES = 13;
const TURNS = 5;
const TURN = 1.05;
const UP = new Vector3(0, 1, 0);

/** A stretch of chain that goes along itself. */
interface Run {
	mesh: Mesh;
	from: Vector3;
	way: Vector3;
}

/** What is seen of a fixture: the part of it that goes, what else moves, how far its bolt is drawn or its lever over, 0 to 1, and how long it still shakes. */
interface Iron {
	of: Fixture;
	all: Group;
	goes: Group;
	bolt: Mesh | null;
	runs: Run[];
	drawn: number;
	shakes: number;
}
/** The component: each fixture that is near, by its entity. */
export const Worked: Iron[] = [];

/** A fixture the player is at and faces, whether it can be worked from there, and what that is called. */
export interface Offer {
	of: Fixture;
	can: boolean;
	what: string;
}

export function at({ feet, me, warren }: Game): Offer | null {
	const look = { x: -Math.sin(me.yaw), z: -Math.cos(me.yaw) };
	let [best, least]: [Offer | null, number] = [null, Infinity];
	const near = warren.fixtures(feet, NEAR + 1);
	for (const of of near) {
		if (of.solid) continue;
		const done = warren.worked.has(of.id);
		const far = before(of, feet);
		const way = out(of).multiplyScalar(-Math.sign(far));
		const off = Math.abs((feet.x - of.x) * way.z - (feet.z - of.z) * way.x);
		const score = Math.abs(far) + off;
		if (Math.abs(far) >= NEAR || Math.abs(feet.y) >= 1 || way.x * look.x + way.z * look.z <= FACED || score >= least) continue;
		if (of.kind === 'gate') {
			if (warren.moved(of)) continue;
			const can = !!of.bolted && far > 0;
			[best, least] = [{ of, can, what: can ? words('prompts.draw_bolt') : words('prompts.try_gate') }, score];
		} else if (far > 0 && off < BESIDE) {
			const what = of.says?.() ?? words(of.kind === 'lever' ? (done ? 'prompts.push_lever' : 'prompts.pull_lever') : done ? 'prompts.let_run' : 'prompts.turn_winch');
			[best, least] = [{ of, can: true, what }, score];
		}
	}
	return best;
}

/** Shows what is built into the dungeon near the player, has it worked, and moves it. */
export function fixtures(game: Game): System {
	const { arrows, ecs, feet, hands, keys, pack, stage, stuff, warren } = game;
	const shapes = new Map<string, BufferGeometry>();
	const shape = (name: string, make: () => BufferGeometry) => {
		if (!shapes.has(name)) shapes.set(name, make());
		return new Mesh(shapes.get(name)!, stuff);
	};
	const { barred } = gripper(game);
	let reach: { iron: Iron; hand: Reach; step: 'in' | 'work' | 'off'; t: number } | null = null;
	const { falls } = warren;
	let near: Fixture[] = [];

	const ironOf = (id: string) => Array.from(query(ecs, [Worked])).map((e) => Worked[e]).find((i) => i.of.id === id);
	/** What a lever or a winch works that is near. */
	const worksOf = (of: Fixture) => near.filter((f) => of.works?.includes(f.id));
	/** How far what it works has gone, 0 to 1. */
	const gone = (of: Fixture) => {
		const [first] = worksOf(of);
		return first ? warren.moved(first) : +warren.worked.has(of.id);
	};

	/** The chain from a lever or a winch up to the ceiling and along to all it works, with a wheel at each corner. */
	function strung(of: Fixture, all: Group): Run[] {
		const runs: Run[] = [];
		const run = (from: Vector3, to: Vector3) => {
			const way = to.clone().sub(from);
			const long = way.length();
			if (long < LINKS * 2) return;
			const mesh = shape(`chain ${long.toFixed(2)}`, () => chain(long - LINKS));
			mesh.quaternion.setFromUnitVectors(UP.clone().negate(), way.normalize());
			// It is wound in, toward the start.
			runs.push({ mesh, from: from.clone(), way: way.clone().negate() });
			all.add(mesh);
		};
		worksOf(of).forEach((to, n) => {
			const spots = route(of, to).map(({ x, z }) => new Vector3(x - of.x, RUNS, z - of.z));
			if (!n) run(spots[0].clone().setY(of.kind === 'lever' ? LEVER.y + 0.34 : DRUM.y + DRUM.r), spots[0]);
			spots.forEach((p, i) => {
				if (i) run(spots[i - 1], p);
				if (i === spots.length - 1 || (n && !i)) return;
				const high = warren.high(Math.floor((p.x + of.x) / CELL), Math.floor((p.z + of.z) / CELL)) - RUNS;
				const wheel = shape(`pulley ${high}`, () => pulley(high));
				const along = spots[i + 1].clone().sub(p);
				wheel.position.copy(p).setY(RUNS);
				wheel.rotation.y = Math.atan2(along.x, along.z) + Math.PI / 2;
				all.add(wheel);
			});
		});
		return runs;
	}

	function show(of: Fixture): void {
		const [all, goes] = [new Group(), new Group()];
		all.position.set(of.x, 0, of.z);
		const turned = new Group();
		turned.rotation.y = heading(of);
		turned.add(goes);
		all.add(turned);
		let pin: Mesh | null = null;
		if (of.kind === 'gate') {
			const { w, h } = sized(of);
			const top = warren.surround(of)[0].hi.y;
			goes.add(shape(`gate ${w} ${h}`, () => gate(w, h)));
			if (of.bolted) goes.add((pin = shape(`bolt ${w}`, () => bolt(w))));
			turned.add(shape(`housing ${w} ${h} ${top}`, () => housing(w, h, top, DEEP)));
			for (const { at, turn, way } of released(of, warren.footing.struck)) {
				const print = shape(`hands ${way}`, () => hand(way).build());
				print.position.copy(at).sub(all.position);
				print.rotation.y = turn;
				all.add(print);
			}
		} else if (of.kind === 'lever') {
			turned.add(shape('plate', plate));
			goes.position.set(0, LEVER.y, LEVER.off);
			goes.add(shape('rod', rod));
		} else {
			turned.add(shape('frame', frame));
			goes.position.set(0, DRUM.y, DRUM.off);
			goes.add(shape('drum', drum));
		}
		const runs = of.works ? strung(of, all) : [];
		stage.world.add(casts(all));
		const e = addEntity(ecs);
		addComponent(ecs, e, Worked);
		Worked[e] = { of, all, goes, bolt: pin, runs, drawn: +warren.worked.has(of.id), shakes: 0 };
	}

	function hide(e: number): void {
		stage.world.remove(Worked[e].all);
		removeEntity(ecs, e);
		delete Worked[e];
	}

	/** Where the hand goes on a fixture, and which way what it holds there runs. */
	function handle({ of, goes }: Iron): { on: Vector3; axis: Vector3 } {
		goes.updateWorldMatrix(true, true);
		const along = (v: Vector3) => v.transformDirection(goes.matrixWorld);
		if (of.kind === 'gate') return { on: goes.children[1].localToWorld(new Vector3(sized(of).w / 2 - BOLT.grip, BOLT.y, 0.05 + BOLT.off)), axis: UP };
		if (of.kind === 'lever') return { on: goes.localToWorld(new Vector3(0, LEVER.grip, 0)), axis: along(UP.clone()) };
		return { on: goes.localToWorld(new Vector3(DRUM.peg, 0, DRUM.crank)), axis: along(new Vector3(1, 0, 0)) };
	}

	function begin({ of, can }: Offer): void {
		const iron = ironOf(of.id);
		if (!iron) return;
		if (!can) {
			iron.shakes = SHAKES;
			pack.news.push(words(of.bolted ? 'news.bolted' : 'news.chained'));
			return;
		}
		const into = out(of).negate();
		const hand: Reach = new Reach(game, (shut): Aim => {
			const { on, axis } = handle(iron);
			return barred(on, into, shut, hand.right, axis);
		});
		reach = { iron, hand, step: 'in', t: 0 };
	}

	/** Has a gate go up, or come down. */
	function send(of: Fixture, up: boolean): void {
		if (warren.worked.has(of.id) === up) return;
		warren.moving.set(of.id, warren.moved(of));
		if (up) {
			warren.worked.add(of.id);
			falls.delete(of.id);
		} else {
			warren.worked.delete(of.id);
			falls.add(of.id);
		}
	}

	const mark = (of: Fixture, done: boolean) => void (done ? warren.worked.add(of.id) : warren.worked.delete(of.id));

	/** Puts a lever the other way, and every other that works the same. */
	function pull(of: Fixture): void {
		const to = !warren.worked.has(of.id);
		mark(of, to);
		for (const f of worksOf(of)) send(f, to);
		for (const f of near) if (f !== of && f.works?.some((id) => of.works?.includes(id))) mark(f, to);
	}

	/** Winds what a winch works up, and says whether it is all the way. A ratchet holds it wherever it is left. */
	function wind(dt: number, of: Fixture): boolean {
		const all = worksOf(of);
		for (const f of all) {
			falls.delete(f.id);
			if (warren.worked.has(f.id)) continue;
			const was = warren.moved(f);
			const now = Math.min(1, was + dt / (TURNS * TURN));
			if (!was) clear(f);
			if (now < 1) warren.moving.set(f.id, now);
			else {
				warren.moving.delete(f.id);
				warren.worked.add(f.id);
			}
		}
		const done = all.every((f) => warren.worked.has(f.id));
		if (done) mark(of, true);
		return done;
	}

	function reaching(dt: number): void {
		if (!reach) return;
		const { iron, hand } = reach;
		const { of } = iron;
		if (game.life.dead !== null) {
			hand.stop();
			reach = null;
			return;
		}
		reach.t += dt;
		const next = (step: 'work' | 'off') => Object.assign(reach!, { step, t: 0 });
		const into = out(of).negate();
		const aside = into.clone().cross(UP);
		// A crank goes toward and away from whoever turns it.
		const hold = of.kind === 'winch' ? iron.goes.localToWorld(new Vector3(DRUM.peg, 0, 0)) : handle(iron).on;
		const to = hold.addScaledVector(into, -BACK[of.kind]).addScaledVector(aside, hand.right ? -ASIDE : ASIDE).sub(feet).setY(0);
		const far = to.length();
		if (reach.step !== 'off') game.led = to.multiplyScalar(Math.min(1 / Math.max(dt, 1e-3), LED / Math.max(far, 1e-6)));
		const turns = of.kind === 'winch' && !warren.worked.has(of.id);
		if (reach.step === 'in') {
			if (hand.has && far < 0.14) next('work');
			else if (reach.t > GIVES_UP + (hand.right ? 0.5 : 0)) next('off');
		} else if (reach.step === 'work' && of.kind === 'winch') {
			if (!turns) {
				mark(of, false);
				for (const f of worksOf(of)) send(f, false);
				next('off');
			} else if (wind(dt, of) || !keys.has('KeyE')) next('off');
		} else if (reach.step === 'work') {
			const share = Math.min(1, reach.t / TAKES[of.kind as 'gate']);
			const back = of.kind === 'lever' && warren.worked.has(of.id);
			iron.drawn = back ? 1 - share * share : share * share;
			if (share >= 1) {
				if (of.kind === 'lever') pull(of);
				else send(of, true);
				next('off');
			}
		}
		const home = hand.update(dt, reach.step !== 'off' && (far < 0.9 || reach.step === 'work'));
		if (reach.step !== 'off') return;
		game.led = null;
		if (home) reach = null;
	}

	/** Whether anyone is under a gate. */
	const under = (of: Fixture) => {
		const { lo, hi } = bars(of, 0);
		const is = (p: { x: number; z: number }) => p.x > lo.x - GIRTH && p.x < hi.x + GIRTH && p.z > lo.z - GIRTH && p.z < hi.z + GIRTH;
		return is(feet) || bodies(game).some((e) => is(Enemy[e].at));
	};

	/** A gate leaves the floor, and whatever leant on it. */
	function clear(of: Fixture): void {
		warren.gone(bars(of, 0));
		arrows.stir();
	}

	/** Takes a gate that is on its way on, notch by notch. */
	function move(dt: number, of: Fixture): void {
		const now = warren.moving.get(of.id);
		if (now === undefined) return;
		const up = warren.worked.has(of.id);
		const held = () => near.some((f) => f.kind === 'winch' && f.works?.includes(of.id)) && !falls.has(of.id);
		if (!up && (held() || under(of))) return;
		const pace = up ? 1 + 0.85 * Math.sin(now * NOTCHES * Math.PI * 2) : 1.6;
		const then = Math.min(1, Math.max(0, now + ((up ? 1 : -1) * dt * pace) / RAISES));
		if (then === +up) warren.moving.delete(of.id);
		else warren.moving.set(of.id, then);
		if (then === 0) falls.delete(of.id);
		if (now === 0) clear(of);
	}

	function pose(iron: Iron): void {
		const { of, goes, shakes } = iron;
		if (of.kind === 'gate') {
			goes.position.y = warren.moved(of) * (sized(of).h - SHOWS);
			goes.position.z = 0.012 * Math.sin(shakes * 60) * (shakes / SHAKES);
			if (iron.bolt) iron.bolt.position.x = -iron.drawn * BOLT.goes;
			return;
		}
		const much = gone(of);
		if (of.kind === 'lever') goes.rotation.z = LEVER.leans * (1 - 2 * iron.drawn);
		else goes.rotation.x = -much * TURNS * Math.PI * 2;
		const travel = much * 2.4;
		for (const { mesh, from, way } of iron.runs) mesh.position.copy(from).addScaledVector(way, (travel % LINKS) - LINKS);
	}

	return (dt) => {
		near = warren.fixtures(feet, SIGHT + 4).filter((f) => !f.solid);
		const all = Array.from(query(ecs, [Worked]));
		for (const e of all) if (!near.some((f) => f.id === Worked[e].of.id)) hide(e);
		for (const f of near) if (!all.some((e) => Worked[e]?.of.id === f.id)) show(f);

		const { works } = game;
		game.works = null;
		if (works && !reach && !hands.holding && !hands.move && !(full(game) && hands.works) && !hands.touch) begin(works);
		reaching(dt);
		for (const e of Array.from(query(ecs, [Worked]))) {
			const iron = Worked[e];
			const { of } = iron;
			if (of.kind === 'gate') move(dt, of);
			// One that was worked from elsewhere goes over too.
			else if (of.kind === 'lever' && reach?.iron !== iron) iron.drawn += Math.min(dt / TAKES.lever, Math.max(-dt / TAKES.lever, +warren.worked.has(of.id) - iron.drawn));
			iron.shakes = Math.max(0, iron.shakes - dt);
			pose(iron);
		}
	};
}
