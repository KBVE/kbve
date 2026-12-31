import { Group, Mesh, Vector3, type Scene } from 'three';
import { asked, calm, free, pays, recipes, spends, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, inkAt, inks, type Ink } from '../gear';
import { CLOSES, HIGH, Plaiting, Rounding, SHOWN, Setting, TOOTH, craftOf, type Craft } from '../jewels';
import { APART, BAND, CLAWS, GEMS, STONES, STRANDS, TOOLS, band, bead, claw, collet, jewelBench, mandrel, spot, strand, tooth, turned } from '../jewelry';
import { nameFor } from '../pack';
import { surface } from '../psx';
import { Shards } from '../shards';
import type { Action, Skill } from '../skill';
import { Menu, entry } from '../tatters';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';

/** How near the bench the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.7;
const LEAVES = 2.5;
const FACED = 0.88;
/** How long a tap or a push of a tool takes, in seconds. */
const DABS = 0.16;
/** How far a claw leans over for each press, in radians, and how far the stone shifts for each it leans, in metres. */
const TIPS = 0.17;
const SHIFTS = 0.009;
/** How many turns of a cord are seen, and how far each is from the next, in metres. */
const TURNS = 12;
const PITCH = 0.0125;

type Work = Rounding | Setting | Plaiting;
type Job = { a: Action; skill: Skill; how: Craft; leaving?: boolean; work: Work; sides: boolean[] };
const FLAWS: Record<string, Word> = { flat: 'jewels.flat', jumps: 'jewels.jumps', scratches: 'jewels.scratches', tangles: 'jewels.tangles', slack: 'jewels.slack' };
const TAKES = { round: 'mallet', set: 'pusher', plait: 'fingers' } as const;
const METALS: Record<string, Ink> = { 'forge-iron-band': 'iron', 'beat-silver-ring': 'steel' };

/** The jeweller's bench by the grindstone, where bands are rounded, stones set and cords plaited. */
export function jeweller(game: Game, scene: Scene): System {
	const { pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 0.5 });
	const hand = new Handwork(game, TOOLS);
	const bits = new Shards(map, INKED);
	const all = new Group();
	all.position.set(GEMS.x, ground(GEMS), GEMS.z);
	all.rotation.y = GEMS.yaw;
	// What is worked on lies in a space of its own: x to the right, y away from the player, z up.
	const space = new Group();
	space.position.set(0, GEMS.high, 0.04);
	space.rotation.x = -Math.PI / 2;
	all.add(new Mesh(jewelBench(), plain), space);
	scene.add(all, bits.mesh);
	all.updateMatrixWorld(true);
	const middle = space.getWorldPosition(new Vector3());

	const rounds = new Group();
	const bands = Object.fromEntries(Object.entries(METALS).map(([ref, ink]) => [ref, band(ink)]));
	const ring = new Mesh(bands['forge-iron-band'], plain);
	const heights = Array.from({ length: HIGH + 1 }, (_, k) => (k ? spot(k) : null));
	const spots = Array.from({ length: 10 }, () => new Mesh(heights[1]!, plain));
	const turns = new Group();
	turns.add(ring, ...spots);
	rounds.add(new Mesh(mandrel(), plain), turns);
	const sets = new Group();
	const stone = new Mesh(STONES['set-sapphire-ring'], lit);
	const claws = Array.from({ length: 6 }, () => {
		const at = new Group();
		at.add(new Mesh(claw(), plain));
		return at;
	});
	sets.add(new Mesh(collet(), plain), stone, ...claws);
	const plaits = new Group();
	const loose = STRANDS.map((ink) => new Mesh(strand(ink), plain));
	const pieces = STRANDS.map((ink) => [turned(ink, false), turned(ink, true)]);
	const laid = Array.from({ length: TURNS }, () => new Mesh(pieces[0][0], plain));
	const teeth = Array.from({ length: Math.ceil(TURNS / TOOTH) + 1 }, () => new Mesh(tooth(), plain));
	const beads = STRANDS.map((ink) => bead(ink));
	const wanted = Array.from({ length: SHOWN }, () => new Mesh(beads[0], lit));
	plaits.add(...loose, ...laid, ...teeth, ...wanted);
	const views: Record<Craft, Group> = { round: rounds, set: sets, plait: plaits };
	for (const v of Object.values(views)) {
		v.visible = false;
		space.add(v);
	}

	let job: Job | null = null;
	let asks: Menu | null = null;
	const left = new Map<string, Job>();
	let dab: { t: number; at: Vector3; does: () => void; done: boolean } | null = null;
	const [eye, look, o, d] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const at3 = (x: number, y: number, z: number) => space.localToWorld(new Vector3(x, y, z));

	/** Where on the work the player looks, in metres from its middle, at a height over the bench. */
	function pointed(z: number): { x: number; y: number } | null {
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return null;
		const p = o.clone().addScaledVector(d, (z - o.z) / d.z);
		return Math.max(Math.abs(p.x), Math.abs(p.y)) > 0.3 ? null : { x: p.x, y: p.y };
	}

	const list = (['smithing', 'leatherworking'] as const).flatMap((skill) => recipes(skill, 'workbench').filter(craftOf).map((a) => ({ a, skill })));
	const menu = () => new Menu(game, 'smithing', words('jewels.bench'), words('jewels.line'), () => list.map(({ a, skill }) => entry(game, skill, a, nameFor(a.outputs![0].item_ref), () => begin(a, skill))));

	function begin(a: Action, skill: Skill): void {
		asks = null;
		const level = skills.level(skill);
		const how = craftOf(a)!;
		const was = left.get(a.ref);
		job = was ? { ...was, leaving: false } : { a, skill, how, sides: [], work: how === 'round' ? new Rounding(a, level) : how === 'set' ? new Setting(a, level) : new Plaiting(a, level) };
		left.delete(a.ref);
		dab = null;
		if (how === 'round') ring.geometry = bands[a.ref];
		if (how === 'set') stone.geometry = STONES[a.ref];
		hand.begin(TAKES[how], middle);
	}

	function leave(): void {
		if (!job || job.leaving) return;
		if (!job.work.finished && !job.work.spoiled) left.set(job.a.ref, job);
		job = { ...job, leaving: true };
		hand.leave();
	}

	function ends(): void {
		const { a, skill, work } = job!;
		if (!spends(pack, a)) pack.news.push(words('news.smith_short'));
		else if (work.spoiled) pack.news.push(words('jewels.spoiled'));
		else {
			if (work.spotless) pack.news.push(words('jewels.spotless'));
			pays(game, skill, a, work.spotless);
		}
		leave();
	}

	function flawed(how: string): void {
		pack.news.push(words(FLAWS[how]));
		game.jolt.x += 0.006;
	}

	/** Which claw is nearest where the player looks. */
	const nearest = (work: Setting, p: { x: number; y: number }): number => {
		const by = Array.from({ length: work.claws }, (_, k) => work.way(k).x * p.x + work.way(k).y * p.y);
		return by.indexOf(Math.max(...by));
	};

	function works(dt: number, strikes: boolean): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work, sides } = job;
		const p = pointed(work instanceof Rounding ? BAND.r : 0.03);
		if (dab) {
			dab.t += dt;
			hand.to = dab.at.clone().addScaledVector(look, dab.t < DABS / 2 ? 0 : -0.05);
			if (dab.t >= DABS / 2 && !dab.done) {
				dab.done = true;
				dab.does();
			}
			if (dab.t >= DABS) dab = null;
		}
		const strike = strikes && !dab && p !== null;
		const does = (at: Vector3, then: () => void) => (dab = { t: 0, at, done: false, does: then });
		if (work instanceof Rounding) {
			work.step(dt);
			const top = at3(0, 0, BAND.r + 0.004);
			if (!dab) hand.to = top.clone().add(new Vector3(0, 0.05, 0));
			if (strike) {
				// It is judged as the button goes down, not as the head lands.
				const how = work.strike();
				does(top, () => bits.burst(top, new Vector3(0, 1, 0), how === 'rounds' ? 6 : 2, inkAt(how === 'rounds' ? 'gold' : 'steel'), 0.5));
				if (how === 'flat') flawed(how);
			}
		} else if (work instanceof Setting) {
			const k = p ? nearest(work, p) : -1;
			const tip = p && at3(work.way(k).x * CLAWS * 1.15, work.way(k).y * CLAWS * 1.15, 0.045);
			if (!dab) hand.to = tip && tip.clone().addScaledVector(look, -0.03);
			if (strike && tip)
				does(tip, () => {
					const how = work.press(k);
					if (how === 'closes') bits.burst(tip, new Vector3(0, 1, 0), 2, inkAt('gold'), 0.25);
					else flawed(how);
				});
		} else {
			if (work.step(dt)) flawed('slack');
			const on = p && p.x < 0;
			const from = at3(on ? -APART : APART, -0.09, 0.01);
			if (!dab) hand.to = p && from.clone().addScaledVector(look, -0.03);
			if (strike) {
				const how = work.cross(!!on);
				if (how === 'lies') sides.push(!!on);
				does(at3(0, -0.04, 0.012), () => {});
				if (how === 'tangles') flawed(how);
			}
		}
		if (work.finished || work.spoiled) ends();
	}

	function show(): void {
		for (const v of Object.values(views)) v.visible = false;
		if (!job || job.leaving) return;
		const { how, sides, work } = job;
		views[how].visible = true;
		if (work instanceof Rounding) {
			turns.rotation.x = -work.turn * Math.PI * 2;
			spots.forEach((m, k) => {
				const s = work.spots[k];
				m.visible = !!s?.high;
				if (!m.visible) return;
				m.geometry = heights[s.high]!;
				// Its own up points out of the band, and at no turn at all it is under the hammer.
				const a = Math.PI / 2 - s.at * Math.PI * 2;
				m.position.set(0, Math.cos(a) * BAND.r, Math.sin(a) * BAND.r);
				m.rotation.x = a;
			});
		} else if (work instanceof Setting) {
			const { x, y } = work.lean;
			stone.position.set(x * SHIFTS, y * SHIFTS, 0.026);
			stone.rotation.set(-y * 0.2, x * 0.2, 0);
			claws.forEach((c, k) => {
				c.visible = k < work.claws;
				if (!c.visible) return;
				const w = work.way(k);
				c.position.set(w.x * CLAWS, w.y * CLAWS, 0);
				c.rotation.z = Math.atan2(w.y, w.x);
				c.children[0].rotation.y = 0.32 - (work.shut[k] / CLOSES) * (CLOSES * TIPS + 0.1);
			});
		} else {
			loose.forEach((m, k) => {
				const side = work.strands.indexOf(k) - 1;
				m.position.set(side * 0.012, -0.02, side ? 0.012 : 0);
				m.rotation.z = side * 0.42;
			});
			laid.forEach((m, k) => {
				const n = work.laid - 1 - k;
				m.visible = n >= 0;
				if (!m.visible) return;
				m.geometry = pieces[work.wants[n]][sides[n] ? 1 : 0];
				m.position.set(0, -0.014 + k * PITCH, 0.01);
			});
			const strung = job.a.ref !== 'plait-rope';
			teeth.forEach((m, k) => {
				const n = Math.floor(work.laid / TOOTH) - k;
				const back = work.laid - n * TOOTH;
				m.visible = strung && n > 0 && back < TURNS;
				m.position.set(n % 2 ? 0.012 : -0.012, -0.014 + back * PITCH, 0.014);
				m.rotation.z = n % 2 ? 0 : Math.PI;
			});
			// The next is the largest, and those after it stand off to the right.
			wanted.forEach((m, k) => {
				const n = work.wants[work.laid + k];
				m.visible = n !== undefined;
				if (!m.visible) return;
				m.geometry = beads[n];
				m.position.set(0.1 + k * 0.032, 0.03, 0.02);
				m.scale.setScalar(k ? 0.75 : 1.35);
			});
		}
	}

	return (dt) => {
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const far = middle.distanceTo(eye);
		const at = !job && calm(game) && far < NEAR && middle.clone().sub(eye).normalize().dot(look) > FACED;
		trades.at = at;
		if (asks) {
			if (pressed.asks || !free(game) || far > LEAVES) asks = trades.talk = null;
			else if (pressed.answers) trades.talk = asks.choose(pressed.answers);
		} else if (at && pressed.asks && free(game)) {
			asks = menu();
			trades.talk = asks.talk();
		}
		if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || far > LEAVES)) leave();
		works(dt, pressed.strikes);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show();
		trades.out = job !== null;
		trades.gauge = gauge();
		trades.says = says(at);
	};

	function gauge(): typeof trades.gauge {
		if (!job || job.leaving) return null;
		const { work } = job;
		const { done, flaws } = work;
		const shades = ['#6a5a48', '#d8b070', '#c0281c'] as const;
		if (work instanceof Plaiting) return { low: true, heat: work.tight, band: { low: 0.25, high: 1 }, done, flaws, shades: ['#c0281c', '#d8b070', '#d8b070'] };
		if (work instanceof Setting) return { low: true, heat: Math.min(1, Math.hypot(work.lean.x, work.lean.y) / (work.most * 1.2)), band: { low: 0, high: 1 / 1.2 }, done, flaws, shades };
		return { low: true, heat: 0, band: null, done, flaws };
	}

	function says(at: boolean): [string, string][] {
		if (!job) return at ? [['E', words('jewels.use')]] : [];
		if (job.leaving) return [];
		const what = gloss(job.a.name);
		const does = job.how === 'round' ? words('jewels.round', { what }) : job.how === 'set' ? words('jewels.set', { what }) : words('jewels.plait', { what });
		return [[words('keys.click'), does], ['E', words('prompts.smith_leave')]];
	}
}
