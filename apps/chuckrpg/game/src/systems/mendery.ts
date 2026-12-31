import { Group, Mesh, Vector3, type Color, type Scene } from 'three';
import { asked, calm, free, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, inkAt, inks, type Ink } from '../gear';
import { POSTS, STONE, TOOLS, dent, place, plate, spine, stake, stone, trestle, type Post } from '../grindery';
import { DEEP, EDGE, Planishing, Whetting, type Mend } from '../mending';
import { surface } from '../psx';
import type { HeldItem } from '../rows';
import { Shards } from '../shards';
import type { Action } from '../skill';
import { Menu, fixes, mends } from '../tatters';
import { ground } from '../valley';
import { gloss, words, type Word } from '../words';
import { Handwork } from './handwork';

/** How near a post the player has to be to work at it, how far off they leave it, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 1.8;
const LEAVES = 2.6;
const FACED = 0.86;
/** How fast the stone goes round at its fastest, in radians a second, and how high the hammer comes up over a plate, in metres. */
const ROUND = 16;
const RAISED = 0.26;

type Job = { a: Action; how: Mend; item: HeldItem; post: Post; leaving?: boolean; work: Whetting | Planishing };
const FLAWS: Record<string, Word> = { burns: 'mend.burns', skids: 'mend.skids', hard: 'mend.hard', beside: 'mend.beside' };

/** The grindstone and the armourer's stake behind the smithy, where blades are ground and dents beaten out. */
export function mendery(game: Game, scene: Scene): System {
	const { pack, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	const map = inks();
	const plain = surface({ map, smooth: true });
	const hand = new Handwork(game, TOOLS);
	const bits = new Shards(map, INKED);
	scene.add(bits.mesh);

	const [grinds, stakes] = POSTS;
	const spaces = new Map(
		POSTS.map((p) => {
			const all = new Group();
			all.position.set(p.x, ground(p), p.z);
			all.rotation.y = p.yaw;
			// What is worked on lies in a space of its own: x to the right, y away from the player, z up.
			const space = new Group();
			space.position.y = p.high;
			space.rotation.x = -Math.PI / 2;
			all.add(space, new Mesh(p === grinds ? trestle() : stake(), plain));
			scene.add(all);
			all.updateMatrixWorld(true);
			return [p, { all, space, middle: space.getWorldPosition(new Vector3()) }];
		}),
	);
	const wheel = new Mesh(stone(), plain);
	wheel.position.set(0, grinds.high - STONE.r - 0.004, 0);
	spaces.get(grinds)!.all.add(wheel);

	const blade = new Group();
	const hot = Array.from({ length: EDGE }, () => surface({ map, smooth: true, glow: 0 }));
	const looks = (['rust', 'iron', 'mail'] as const).map((ink) => Array.from({ length: EDGE }, (_, k) => place(k, grinds.wide, ink)));
	const places = hot.map((m, k) => new Mesh(looks[0][k], m));
	blade.add(new Mesh(spine(grinds.wide), plain), ...places);
	blade.visible = false;
	spaces.get(grinds)!.space.add(blade);
	const beaten = new Group();
	const plates = Object.fromEntries((['steel', 'iron', 'mail', 'crust', 'gold', 'crystal', 'dark', 'malachite'] as Ink[]).map((i) => [i, plate(i)]));
	const face = new Mesh(plates.iron, plain);
	face.scale.set(stakes.wide, stakes.wide * 0.8, 0.5);
	face.position.z = -0.03;
	const hollows = Array.from({ length: DEEP + 1 }, (_, k) => dent(k));
	const dents = Array.from({ length: 6 }, () => new Mesh(hollows[1], plain));
	beaten.add(face, ...dents);
	beaten.visible = false;
	spaces.get(stakes)!.space.add(beaten);

	let job: Job | null = null;
	let asks: { post: Post; menu: Menu } | null = null;
	let held = false;
	let falls = 0;
	const [eye, look, o, d] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];

	const faced = (): Post | null =>
		POSTS.find((p) => {
			const to = spaces.get(p)!.middle.clone().sub(eye);
			return to.length() < NEAR && to.normalize().dot(look) > FACED;
		}) ?? null;
	/** Where over a post the player looks, in metres from its middle. */
	function pointed(p: Post): { x: number; y: number } | null {
		const { space } = spaces.get(p)!;
		space.worldToLocal(o.copy(eye));
		space.worldToLocal(d.copy(eye).add(look)).sub(o);
		if (d.z > -0.05) return null;
		const at = o.clone().addScaledVector(d, -o.z / d.z);
		return Math.abs(at.x) > p.wide * 0.75 || Math.abs(at.y) > 0.32 ? null : { x: at.x, y: at.y };
	}
	const out = (p: Post, x: number, y: number, z: number) => spaces.get(p)!.space.localToWorld(new Vector3(x, y, z));

	function begin(post: Post, a: Action, item: HeldItem, how: Mend): void {
		const level = game.skills.level('smithing');
		asks = null;
		job = { a, how, item, post, work: how === 'whet' ? new Whetting(a, level) : new Planishing(a, level) };
		held = false;
		falls = 0;
		if (how === 'planish') face.geometry = plates[METALS.find(([of]) => of.test(item.item_ref))?.[1] ?? 'iron'];
		hand.begin(how === 'whet' ? 'grip' : 'hammer', spaces.get(post)!.middle);
	}

	function leave(): void {
		if (!job || job.leaving) return;
		job.leaving = true;
		hand.leave();
	}

	function flawed(how: string): void {
		pack.news.push(words(FLAWS[how]));
		game.jolt.x += 0.008;
	}

	function works(dt: number, { holds, turns }: { holds: boolean; turns: boolean }): void {
		if (!job || job.leaving || !hand.ready) return;
		const { work, post } = job;
		const p = pointed(post);
		if (work instanceof Whetting) {
			if (turns) work.tread();
			// The blade goes where it is looked, so that the stone is on the place the other way along it.
			const x = p ? Math.max(-0.5, Math.min(0.5, p.x / post.wide)) * post.wide : blade.position.x;
			blade.position.set(x, 0, holds && p ? 0 : 0.045);
			hand.to = out(post, x + post.wide / 2 + 0.07, 0, blade.position.z + 0.01);
			const how = work.step(dt, p ? 0.5 - x / post.wide : null, holds);
			if (how === 'grinds' || how === 'slow') {
				if (Math.random() < dt * (how === 'grinds' ? 60 : 8)) bits.burst(out(post, 0, 0.03, 0.01), look.clone().setY(0.4), 1, inkAt('potion'), 1.1);
			} else if (how !== 'idle') flawed(how);
		} else {
			const at = p ? { x: p.x / (post.wide / 2), y: p.y / (post.wide * 0.4) } : null;
			if (holds && at) work.raise(dt);
			else if (held && at) {
				const force = work.lift;
				const how = work.fall(at.x, at.y);
				falls = 0.12;
				if (how !== 'light') bits.burst(out(post, p!.x, p!.y, 0.02), new Vector3(0, 1, 0), 2 + Math.round(force * 5), inkAt(how === 'takes' ? 'gold' : 'steel'), 0.6);
				if (how === 'takes') game.jolt.x += 0.003;
				else if (how !== 'light') flawed(how);
			} else if (!at) work.lift = 0;
			held = holds && !!at;
			falls = Math.max(0, falls - dt);
			hand.to = p && out(post, p.x, p.y, falls ? 0.005 : 0.04 + work.lift * RAISED);
		}
		if (work.finished || work.spoiled) {
			fixes(game, job.a, job.how, job.item, work);
			leave();
		}
	}

	function show(dt: number): void {
		const at = job && !job.leaving ? job : null;
		const work = at?.work;
		blade.visible = work instanceof Whetting;
		beaten.visible = work instanceof Planishing;
		if (work instanceof Whetting) {
			wheel.rotation.x -= work.spin * ROUND * dt;
			places.forEach((m, k) => {
				m.geometry = looks[work.dull[k] > 0.4 ? 0 : work.dull[k] > 0 ? 1 : 2][k];
				hot[k].uniforms.uGlow.value = work.hot[k] * 1.4;
				(hot[k].uniforms.uTint.value as Color).setRGB(1, 1 - 0.55 * work.hot[k], 1 - 0.8 * work.hot[k]);
			});
		} else if (work instanceof Planishing)
			work.dents.forEach(({ x, y, deep }, k) => {
				const m = dents[k];
				m.visible = deep > 0;
				m.geometry = hollows[deep] ?? hollows[1];
				const [px, py] = [(x * stakes.wide) / 2, y * stakes.wide * 0.4];
				// On the curve of the plate, and tipped as that is there.
				const r2 = Math.min(0.96, (px / (stakes.wide / 2)) ** 2 + (py / (stakes.wide * 0.4)) ** 2);
				m.position.set(px, py, 0.001 + 0.03 * Math.sqrt(1 - r2) - 0.03);
			});
	}

	const all = (post: Post) => (post === grinds ? (['whet'] as const) : (['planish'] as const));
	return (dt) => {
		const pressed = asked(trades);
		bits.update(dt, eye);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		const at = !job && calm(game) ? faced() : null;
		trades.at = at !== null;
		if (asks) {
			if (pressed.asks || !free(game) || spaces.get(asks.post)!.middle.distanceTo(eye) > LEAVES) asks = trades.talk = null;
			else if (pressed.answers) trades.talk = asks.menu.choose(pressed.answers);
		} else if (at && pressed.asks && free(game)) {
			const own = () => mends(game, all(at), (a, item, how) => begin(at, a, item, how));
			const menu = new Menu(game, 'smithing', words(at === grinds ? 'mend.stone' : 'mend.stake'), words(own().length ? (at === grinds ? 'mend.stone_line' : 'mend.stake_line') : 'mend.nothing'), own);
			asks = { post: at, menu };
			trades.talk = menu.talk();
		}
		if (job && !job.leaving && (pressed.asks || game.life.dead !== null || game.rides || spaces.get(job.post)!.middle.distanceTo(eye) > LEAVES)) leave();
		works(dt, pressed);
		hand.update(dt);
		if (job?.leaving && !hand.out) job = null;
		show(dt);
		trades.out = job !== null;
		trades.gauge = gauge();
		trades.says = says(at);
	};

	function gauge(): typeof trades.gauge {
		if (!job || job.leaving) return null;
		const { work, post } = job;
		const { done, flaws } = work;
		if (work instanceof Whetting) return { low: true, heat: work.spin, band: work.band, done, flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] };
		const p = pointed(post);
		const on = p ? work.under(p.x / (post.wide / 2), p.y / (post.wide * 0.4)) : null;
		const want = on ? Planishing.wants(on.deep) : 0;
		return { low: true, heat: work.lift, band: on ? { low: want - work.near, high: Math.min(1, want + work.near) } : null, done, flaws, shades: ['#6a5a48', '#d8b070', '#c0281c'] };
	}

	function says(at: Post | null): [string, string][] {
		if (!job) return at ? [['E', words(at === grinds ? 'mend.use_stone' : 'mend.use_stake')]] : [];
		if (job.leaving) return [];
		const what = gloss(job.a.name);
		const mouse = words('keys.hold', { key: words('keys.mouse') });
		const stop: [string, string] = ['E', words('prompts.smith_leave')];
		return job.work instanceof Whetting ? [['R', words('mend.tread')], [mouse, words('mend.whet', { what })], stop] : [[mouse, words('mend.beat', { what })], stop];
	}
}
/** What each kind of armour is beaten out of. */
const METALS: readonly [RegExp, Ink][] = [[/^bronze/, 'crust'], [/^gold/, 'gold'], [/^crystal/, 'crystal'], [/^blackened/, 'dark'], [/^verdant/, 'malachite'], [/^chain/, 'mail'], [/^vanguard/, 'steel']];
