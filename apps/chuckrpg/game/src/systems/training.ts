import { Group, Mesh, Vector3, type Scene } from 'three';
import { along, asked, calm, ease, pays, trade } from '../craft';
import { Binding, DRILLS, MARKS, Pell, Wisp, drill } from '../drills';
import type { Game, System } from '../game';
import { INKED, inkAt, inks, type Ink } from '../gear';
import { surface } from '../psx';
import { Shards } from '../shards';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { OUT, STANDS, TOOLS, WAYS, YARD, mark, wisp, type Ground } from '../yard';
import { Handwork } from './handwork';

/** How near a thing of the yard the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2;
const LEAVES = 2.8;
const FACED = 0.88;
/** How long a blow takes from the shoulder to the straw and back, in seconds. */
const BLOW = 0.26;

type Work = Pell | Wisp | Binding;
type Job = { ground: Ground; work: Work; leaving?: boolean };
const FLAWS: Record<string, Word> = { late: 'drills.late', wide: 'drills.wide', feint: 'drills.feint', away: 'drills.away', strays: 'drills.strays' };
const TAKES = { pell: 'waster', wisp: 'wand', bones: 'charm' } as const;
const SAYS = { pell: 'drills.pell', wisp: 'drills.wisp', bones: 'drills.bones' } as const;
const SOULS: readonly Ink[] = ['azure', 'violet', 'emerald'];

/** The training yard west of the smithy: a pell for the sword, a ring for the will and a cairn for the dead. */
export function training(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 1 });
	const hand = new Handwork(game, TOOLS);
	const bits = new Shards(map, INKED);
	scene.add(bits.mesh);
	/** Each one's things, and a space before it: x to the right, y up and z toward the player. */
	const spaces = new Map(
		YARD.map((g) => {
			const all = new Group();
			all.position.set(g.x, ground(g), g.z);
			all.rotation.y = g.yaw;
			const space = new Group();
			space.position.set(0, g.high, g.before);
			const body = new Mesh(STANDS[g.at](), plain);
			all.add(body, space);
			scene.add(all);
			all.updateMatrixWorld(true);
			return [g, { body, space, middle: space.getWorldPosition(new Vector3()) }];
		}),
	);
	const of = (at: Ground['at']) => spaces.get(YARD.find((g) => g.at === at)!)!;
	const calls = { gold: mark('gold'), red: mark('red') };
	const call = new Mesh(calls.gold, lit);
	of('pell').space.add(call);
	const [held, frayed] = [wisp('azure'), wisp('ruby')];
	const spirit = new Mesh(held, lit);
	of('wisp').space.add(spirit);
	const lights = SOULS.map((ink) => new Mesh(wisp(ink), lit));
	of('bones').space.add(...lights);

	let job: Job | null = null;
	let blow: { t: number; at: Vector3; does: () => void; done: boolean } | null = null;
	/** How far the pell rocks yet, and how long the player has been at it. */
	let rocks = 0;
	const [eye, look, o, d] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];

	const faced = (): Ground | null =>
		YARD.find((g) => {
			const to = spaces.get(g)!.middle.clone().sub(eye);
			return to.length() < NEAR && to.normalize().dot(look) > FACED;
		}) ?? null;
	function pointed({ space }: { space: Group }): { x: number; y: number } | null {
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return null;
		const p = o.clone().addScaledVector(d, -o.z / d.z);
		return Math.max(Math.abs(p.x), Math.abs(p.y)) > 1.2 ? null : { x: p.x, y: p.y };
	}

	function begin(g: Ground): void {
		const a = drill(g.at);
		const level = skills.level(DRILLS[g.at][0]);
		job = { ground: g, work: g.at === 'pell' ? new Pell(a, level) : g.at === 'wisp' ? new Wisp(a, level) : new Binding(a, level) };
		blow = null;
		hand.begin(TAKES[g.at], null);
	}

	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}

	function flawed(how: string): void {
		pack.news.push(words(FLAWS[how]));
		game.jolt.x += 0.006;
	}

	/** Which of the lights is nearest where the player looks. */
	const nearest = (p: { x: number; y: number }): number => {
		const by = WAYS.map((a) => Math.cos(a) * p.x + Math.sin(a) * p.y);
		return by.indexOf(Math.max(...by));
	};
	const lightAt = (k: number, out: number) => ({ x: Math.cos(WAYS[k]) * (OUT.near + (OUT.far - OUT.near) * out), y: Math.sin(WAYS[k]) * (OUT.near + (OUT.far - OUT.near) * out) });

	function works(dt: number, { holds, strikes }: { holds: boolean; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work } = job;
		const own = spaces.get(job.ground)!;
		const p = pointed(own);
		const at = p && own.space.localToWorld(new Vector3(p.x, p.y, 0.02));
		if (work instanceof Pell) {
			if (work.step(dt)) flawed('late');
			if (blow) {
				blow.t += dt;
				const k = blow.t / BLOW;
				// Back over the shoulder, through the straw, and off it again.
				hand.to = blow.at.clone().addScaledVector(look, k < 0.3 ? -0.45 : k < 0.6 ? 0.03 : -0.3);
				if (k < 0.3) hand.to.y += 0.3;
				if (k >= 0.45 && !blow.done) {
					blow.done = true;
					blow.does();
				}
				if (k >= 1) blow = null;
			} else hand.to = at && at.clone().addScaledVector(look, -0.35);
			if (strikes && p && at && !blow) {
				// What is struck is judged as the arm sets off, for the call may change before it is there.
				const how = work.strike(p);
				blow = {
					t: 0, at, done: false,
					does: () => {
						rocks = 1;
						bits.burst(at, look.clone().negate().setY(0.4), how === 'lands' ? 9 : 3, inkAt('crumb'), 0.8);
						game.jolt.x -= 0.004;
					},
				};
				if (how !== 'lands') flawed(how);
			}
		} else if (work instanceof Wisp) {
			hand.to = at && at.clone().addScaledVector(look, -0.45);
			const how = work.step(dt, p, holds);
			if (how === 'away') flawed(how);
			else if (how === 'holds' && Math.random() < dt * 24) bits.burst(own.space.localToWorld(new Vector3(work.at.x, work.at.y, 0.03)), look.clone().negate(), 1, inkAt('diamond'), 0.4);
		} else {
			hand.to = at && at.clone().addScaledVector(look, -0.45);
			if (work.step(dt, holds && p ? nearest(p) : null) !== null) flawed('strays');
		}
		if (work.finished) {
			const [skill] = DRILLS[job.ground.at];
			if (work.spotless) pack.news.push(words('drills.spotless'));
			const a = drill(job.ground.at);
			if (skills.level(skill) >= (a.outgrown_level ?? Infinity)) pack.news.push(words('drills.outgrown'));
			pays(game, skill, a, work.spotless);
			leave();
		} else if (work.spoiled) {
			pack.news.push(words('drills.lost'));
			leave();
		}
	}

	function show(dt: number, now: number): void {
		const work = job && !job.leaving && hand.ready ? job.work : null;
		rocks *= Math.exp(-dt * 5);
		of('pell').body.rotation.x = -0.05 * rocks * Math.cos(now * 26);
		call.visible = work instanceof Pell;
		if (work instanceof Pell) {
			call.geometry = work.feint ? calls.red : calls.gold;
			const { x, y } = MARKS[work.at];
			call.position.set(x, y, 0);
			call.scale.setScalar(0.8 + 0.9 * work.left);
		}
		spirit.visible = work instanceof Wisp;
		if (work instanceof Wisp) {
			spirit.position.set(work.at.x, work.at.y, 0.03);
			spirit.geometry = work.hold > 0.35 ? held : frayed;
			spirit.rotation.z = now * 3;
			spirit.scale.setScalar(1.25 - 0.5 * work.done + 0.12 * Math.sin(now * 19));
		}
		lights.forEach((m, k) => {
			// They hover about the cairn when nobody is at it.
			const out = work instanceof Binding ? work.out[k] : 0.1 + 0.05 * Math.sin(now * 0.7 + k * 2);
			const { x, y } = lightAt(k, out);
			m.position.set(x + 0.012 * Math.sin(now * 2.1 + k), y + 0.012 * Math.cos(now * 1.7 + k), 0.03);
			m.scale.setScalar(work instanceof Binding ? 0.8 + 0.7 * out : 0.5);
			m.rotation.z = now * (1 + k * 0.4);
		});
	}

	return (dt, now) => {
		const near = YARD.some((g) => Math.hypot(feet.x - g.x, feet.z - g.z) < 30);
		if (!near && !job) {
			trades.at = trades.out = false;
			trades.gauge = null;
			trades.says = [];
			return;
		}
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && calm(game) ? faced() : null;
		trades.at = at !== null;
		if (at && pressed.asks) begin(at);
		else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || spaces.get(job.ground)!.middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show(dt, now);
		trades.out = job !== null;
		trades.gauge = gauge();
		trades.says = says(at);
	};

	function gauge(): typeof trades.gauge {
		if (!job || job.leaving) return null;
		const { work } = job;
		const { done, flaws } = work;
		const shades = ['#c0281c', '#d8b070', '#d8b070'] as const;
		if (work instanceof Pell) return { low: true, heat: work.left, band: { low: 0.2, high: 1 }, done, flaws, shades };
		if (work instanceof Wisp) return { low: true, heat: work.hold, band: { low: 0.35, high: 1 }, done, flaws, shades };
		return { low: true, heat: 1 - Math.max(...work.out), band: { low: 0.25, high: 1 }, done, flaws, shades };
	}

	function says(at: Ground | null): [string, string][] {
		if (!job) {
			if (!at) return [];
			const [skill] = DRILLS[at.at];
			const level = skills.level(skill);
			const a = drill(at.at);
			return [['E', words(ease(a, level) >= 1 ? 'drills.known' : 'drills.begin', { what: gloss(a.name), level, much: along(skills, skill, level) })]];
		}
		if (job.leaving) return [];
		const key = job.ground.at === 'pell' ? words('keys.click') : words('keys.hold', { key: words('keys.mouse') });
		return [[key, words(SAYS[job.ground.at])], ['E', words('prompts.smith_leave')]];
	}
}
