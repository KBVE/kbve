import { Group, Mesh, Vector3, type Scene } from 'three';
import { along as share, asked, calm, ease, pays, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, inkAt, inks } from '../gear';
import { BONES, COMES, GLYPHS, Glyph, LIES, LOOSE, Ossuary, PROOFS, Quintain, along, proof } from '../proofs';
import { CORNERS, GROUNDS, PIECE, SHAPES, STANDS, called, line, mace, type Stand } from '../proving';
import { surface } from '../psx';
import { Shards } from '../shards';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { TOOLS } from '../yard';
import { Handwork } from './handwork';

/** How near a thing the player has to be, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2.1;
const LEAVES = 3;
const FACED = 0.86;
/** How long a parry takes, in seconds. */
const MEETS = 0.24;

type Job = { stand: Stand; work: Quintain | Glyph | Ossuary; leaving?: boolean };
const FLAWS: Record<string, Word> = { struck: 'proofs.struck', early: 'proofs.early', misses: 'proofs.misses', strays: 'proofs.strays', burns: 'proofs.burns', wrong: 'proofs.wrong', late: 'proofs.late' };
const TAKES = { quintain: 'waster', glyph: 'wand', ossuary: 'charm' } as const;
const SAYS = { quintain: 'proofs.quintain', glyph: 'proofs.glyph', ossuary: 'proofs.ossuary' } as const;

/** The proving ground beyond the training yard: a quintain for the sword, a slate for the will and a board for the dead. */
export function proving(game: Game, scene: Scene): System {
	const { feet, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const lit = surface({ map, smooth: true, glow: 0.9 });
	const pale = surface({ map, smooth: true, glow: 0.25 });
	const hand = new Handwork(game, TOOLS);
	const bits = new Shards(map, INKED);
	scene.add(bits.mesh);
	/** Each one's things, and a space before it: x to the right, y up and z toward the player. */
	const spaces = new Map(
		GROUNDS.map((g) => {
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
	const of = (at: Stand['at']) => spaces.get(GROUNDS.find((g) => g.at === at)!)!;
	const heads = { iron: mace('iron'), gold: mace('gold') };
	const maces = COMES.map(() => new Mesh(heads.iron, plain));
	of('quintain').space.add(...maces);
	const glyphs = GLYPHS.map((g) => ({ faint: line(g, 'ash', 0.018), drawn: line(g, 'azure', 0.034), burnt: line(g, 'vitality', 0.026) }));
	const lines = { faint: new Mesh(glyphs[0].faint, plain), drawn: new Mesh(glyphs[0].drawn, lit), burnt: new Mesh(glyphs[0].burnt, lit) };
	lines.drawn.position.z = 0.008;
	lines.burnt.position.z = 0.012;
	of('glyph').space.add(...Object.values(lines));
	const bones = BONES.map((b) => new Mesh(SHAPES[b](), pale));
	const call = new Mesh(called(), lit);
	of('ossuary').space.add(...bones, call);

	let job: Job | null = null;
	let meets: { t: number; at: Vector3 } | null = null;
	let rocks = 0;
	const [eye, look, o, d] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];

	const faced = (): Stand | null =>
		GROUNDS.find((g) => {
			const to = spaces.get(g)!.middle.clone().sub(eye);
			return to.length() < NEAR && to.normalize().dot(look) > FACED;
		}) ?? null;
	function pointed(space: Group): { x: number; y: number } | null {
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return null;
		const p = o.clone().addScaledVector(d, -o.z / d.z);
		return Math.max(Math.abs(p.x), Math.abs(p.y)) > 1.2 ? null : { x: p.x, y: p.y };
	}
	function begin(g: Stand): void {
		const a = proof(g.at);
		const level = skills.level(PROOFS[g.at][0]);
		if (level < a.required_level) return void pack.news.push(words('proofs.low', { level: a.required_level }));
		job = { stand: g, work: g.at === 'quintain' ? new Quintain(a, level) : g.at === 'glyph' ? new Glyph(a, level) : new Ossuary(a, level) };
		meets = null;
		hand.begin(TAKES[g.at], null);
	}
	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}
	function flawed(how: string): void {
		pack.news.push(words(FLAWS[how]));
		game.jolt.x += how === 'struck' ? 0.02 : 0.006;
	}

	function works(dt: number, { holds, strikes }: { holds: boolean; strikes: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { stand, work } = job;
		const { space } = spaces.get(stand)!;
		const p = pointed(space);
		const at = p && space.localToWorld(new Vector3(p.x, p.y, 0.02));
		hand.to = at && at.clone().addScaledVector(look, -0.42);
		if (work instanceof Quintain) {
			if (work.step(dt) === 'struck') {
				flawed('struck');
				rocks = 1;
			}
			if (meets && (meets.t += dt) > MEETS) meets = null;
			if (strikes && p && at && !meets) {
				const how = work.parry(p);
				meets = { t: 0, at };
				if (how === 'parries') {
					rocks = 1;
					bits.burst(at, look.clone().negate().setY(0.5), 9, inkAt('gold'), 1);
				} else flawed(how);
			}
			if (meets) hand.to = meets.at.clone().addScaledVector(look, meets.t < MEETS / 2 ? -0.05 : -0.3);
		} else if (work instanceof Glyph) {
			const { at: k } = work;
			const tip = along(work.line, work.drawn);
			const how = work.step(dt, p, holds);
			if (how === 'strays' || how === 'burns') flawed(how);
			else if (how === 'whole') for (const u of [0.2, 0.7, 1.2, 1.6]) bits.burst(space.localToWorld(new Vector3(along(GLYPHS[k], u).x, along(GLYPHS[k], u).y, 0.03)), look.clone().negate(), 4, inkAt('azure'), 0.8);
			else if (how === 'draws' && Math.random() < dt * 30) bits.burst(space.localToWorld(new Vector3(tip.x, tip.y, 0.03)), look.clone().negate(), 1, inkAt('diamond'), 0.4);
		} else {
			if (work.step(dt)) flawed('late');
			const k = p ? work.pointed(p) : -1;
			const how = strikes && k >= 0 ? work.takes(k) : null;
			if (how === 'wrong') flawed(how);
			else if (how === 'lays' && at) bits.burst(at, look.clone().negate(), 5, inkAt('linen'), 0.5);
		}
		if (work.finished) {
			const [skill] = PROOFS[stand.at];
			const a = proof(stand.at);
			pack.news.push(words(work.spotless ? 'drills.spotless' : 'proofs.done'));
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
		of('quintain').body.rotation.y = 0.09 * rocks * Math.sin(now * 24);
		maces.forEach((m, k) => {
			const comes = work instanceof Quintain && work.at === k;
			const t = comes ? work.t : 0;
			const { x, y } = COMES[k];
			// Out to the side as it is drawn back, and round to the front as it comes.
			const wide = 1 + 0.45 * Math.sin(Math.PI * Math.min(1, t + 0.25));
			m.position.set(x * wide, y * wide, -0.45 + 0.5 * t ** 2);
			m.geometry = comes && work.close ? heads.gold : heads.iron;
			m.material = comes && work.close ? lit : plain;
		});
		const on = work instanceof Glyph ? work : null;
		const k = on ? Math.min(on.at, GLYPHS.length - 1) : Math.floor(now / 6) % GLYPHS.length;
		lines.faint.geometry = glyphs[k].faint;
		lines.drawn.visible = lines.burnt.visible = on !== null;
		if (on) {
			const [fire, tip] = [on.fire, on.drawn].map((u) => Math.round(Math.max(0, u) / PIECE) * CORNERS);
			lines.drawn.geometry = glyphs[k].drawn;
			lines.drawn.geometry.setDrawRange(0, tip);
			lines.burnt.geometry = glyphs[k].burnt;
			lines.burnt.geometry.setDrawRange(0, Math.min(fire, tip));
		}
		const rest = work instanceof Ossuary ? work : null;
		bones.forEach((m, n) => {
			const loose = rest ? rest.loose.indexOf(BONES[n]) : -1;
			const { x, y } = loose < 0 ? LIES[BONES[n]] : LOOSE[loose];
			m.position.set(x, y, 0.03);
			m.scale.setScalar(loose < 0 ? 1 : 1.1);
		});
		call.visible = !!rest?.wants;
		if (rest?.wants) {
			call.position.set(LIES[rest.wants].x, LIES[rest.wants].y, 0.05);
			call.scale.setScalar(0.7 + 0.5 * rest.left);
		}
	}

	return (dt, now) => {
		const near = GROUNDS.some((g) => Math.hypot(feet.x - g.x, feet.z - g.z) < 30);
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
		else if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || spaces.get(job.stand)!.middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show(dt, now);
		trades.out = job !== null;
		const work = job && !job.leaving ? job.work : null;
		const shades = ['#c0281c', '#d8b070', '#d8b070'] as const;
		trades.gauge = work && {
			low: true, done: work.done, flaws: work.flaws, shades,
			...(work instanceof Quintain ? { heat: work.t, band: { low: 0.66, high: 1 }, shades: ['#6a5a48', '#d8b070', '#c0281c'] as const } : work instanceof Glyph ? { heat: work.lead, band: { low: 0.3, high: 1 } } : { heat: work.left, band: { low: 0.25, high: 1 } }),
		};
		trades.says = says(at);
	};

	function says(at: Stand | null): [string, string][] {
		if (job) {
			if (job.leaving) return [];
			const key = job.stand.at === 'glyph' ? words('keys.hold', { key: words('keys.mouse') }) : words('keys.click');
			return [[key, words(SAYS[job.stand.at])], ['E', words('prompts.smith_leave')]];
		}
		if (!at) return [];
		const [skill] = PROOFS[at.at];
		const [a, level] = [proof(at.at), skills.level(skill)];
		return [['E', words(ease(a, level) >= 1 ? 'drills.known' : 'drills.begin', { what: gloss(a.name), level, much: share(skills, skill, level) })]];
	}
}
