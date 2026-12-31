import { CircleGeometry, ConeGeometry, Group, Mesh, SphereGeometry, Vector3, type Scene } from 'three';
import { asked, free, pays, spends, trade } from '../craft';
import type { Game, System } from '../game';
import { INKED, inkAt, inks, part, whole } from '../gear';
import { surface } from '../psx';
import { Shards } from '../shards';
import { growth } from '../sources';
import { GROWS, NICKS, Rocking, SCRAPES, Scraping, TUFTS, known, loose, workOf } from '../stone';
import { takes } from '../tally';
import { ground } from '../valley';
import { gloss, words } from '../words';
import { Bench } from './bench';

/** How near a stone has to be to be set to, and to be drawn, in metres, and how near the middle of the view, as a cosine. */
const REACH = 1.9;
const SEEN = 45;
const FACED = 0.8;
/** How large a stone is, and how far it leans before it comes out, in metres and radians. */
const R = 0.17;
const LEANS = 0.5;
/** How long a freed stone takes to come to the hand, in seconds. */
const COMES = 0.45;
const DOWN = new Vector3(0, -1, 0);
const UP = new Vector3(0, 1, 0);

/** The loose stones of the valley, which are rocked out of the ground by hand, and the scraping of moss off one, wherever the player is. */
export function stones(game: Game, below: Scene, above: Scene): System {
	const { feet, hands, me, pack, skills, stage } = game;
	const { camera } = stage;
	const own = trade();
	game.trades.push(own);
	const sheet = inks();
	const drab = surface({ map: sheet, smooth: true });
	const rock = (mossy: boolean) => whole([
		part(new SphereGeometry(R, 7, 5), 'slate', [0, R * 0.45, 0], [0.3, 0.7, 0.1], [1.2, 0.8, 1]),
		part(new SphereGeometry(R * 0.5, 5, 4), 'slate', [R * 0.55, R * 0.35, R * 0.4], [0.9, 0.2, 0.6], [1.1, 0.9, 1]),
		...(mossy ? [part(new SphereGeometry(R * 0.99, 7, 4, 0, Math.PI * 2, 0, 1.25), 'moss', [0, R * 0.5, 0], [0.12, 0.7, 0.2], [1.2, 0.82, 1.02])] : []),
	]);
	const shapes = { bare: rock(false), mossy: rock(true), bed: part(new CircleGeometry(R * 1.15, 9).rotateX(-Math.PI / 2), 'dark', [0, 0.012, 0]) };
	const rubble: Record<string, number> = {};
	for (const s of loose()) {
		const left = Number(game.resumes?.outside?.stones?.[known(s)]);
		if (left > 0) rubble[known(s)] = Math.min(GROWS, left);
	}
	game.keeps.push((save) => void (save.outside!.stones = Object.fromEntries(Object.entries(rubble).map(([k, left]) => [k, Math.ceil(left)]))));
	const all = loose().map((s) => {
		const [stone, bed] = [new Mesh(s.mossy ? shapes.mossy : shapes.bare, drab), new Mesh(shapes.bed, drab)];
		const at = new Group();
		at.add(stone, bed);
		at.position.set(s.x, ground(s), s.z);
		at.scale.setScalar(s.size);
		stone.rotation.y = s.yaw;
		at.visible = false;
		above.add(at);
		return { s, at, stone };
	});
	const chips = new Shards(sheet, INKED);
	above.add(chips.mesh);
	game.later.push(chips.mesh);

	const bare = new Bench(game, null, 0.04);
	bare.back.set(0.3, -0.35, 0.88).normalize();
	let rocks: { of: (typeof all)[number]; work: Rocking } | null = null;
	let comes: { of: (typeof all)[number]; left: number } | null = null;

	// The stone that is scraped, with its moss in tufts, and a knife for it.
	const knife = new Mesh(whole([part(new ConeGeometry(0.011, 0.1, 4).scale(1, 1, 0.3), 'iron', [0, 0.085, 0]), part(new SphereGeometry(0.014, 5, 4).scale(1, 3, 0.8), 'yew', [0, 0, 0])]), surface({ map: sheet, smooth: true, place: camera.matrixWorld }));
	const blade = new Bench(game, knife, 0.13);
	const turned = new Group();
	const tufts = Array.from({ length: TUFTS }, () => new Mesh(part(new SphereGeometry(0.36, 6, 4), 'moss', [0, 0, 0], [0, 0, 0], [1, 1, 0.55]), drab));
	turned.add(new Mesh(part(new SphereGeometry(1, 8, 6), 'slate', [0, 0, 0], [0.2, 0.4, 0.1], [1, 0.94, 1]), drab), ...tufts);
	blade.board.add(turned);
	below.add(blade.board);
	let scrapes: Scraping | null = null;

	const nearest = (): (typeof all)[number] | null => {
		if (!game.outside) return null;
		const way = { x: -Math.sin(me.yaw), z: -Math.cos(me.yaw) };
		let best = null;
		let near = REACH;
		for (const one of all) {
			const [dx, dz] = [one.s.x - feet.x, one.s.z - feet.z];
			const far = Math.hypot(dx, dz);
			if (far >= near || rubble[known(one.s)] || Math.abs(one.at.position.y - feet.y) > 1 || (far > 0.5 && (dx * way.x + dz * way.z) / far < FACED)) continue;
			[best, near] = [one, far];
		}
		return best;
	};

	function push(): void {
		const { of, work } = rocks!;
		const right = work.push();
		bare.goes([{ long: 0.07, to: () => hands.right.aim({ at: [0.1, -0.2, -0.62], point: [-0.1, 0.35, -0.9], palm: [0, -0.8, -0.5], curl: 0.25 }) }]);
		chips.floor = of.at.position.y;
		chips.burst(of.at.position, UP, right ? 4 : 2, inkAt('dark'), 0.3);
		me.pitch -= right ? 0.006 : 0.014;
		if (!right) pack.news.push(words('news.stone_stops'));
		if (!work.finished) return;
		chips.burst(of.at.position, UP, 12, inkAt('dark'), 0.4);
		comes = { of, left: COMES };
		rubble[known(of.s)] = GROWS;
		takes(growth(`stone ${known(of.s)}`), () => pays(game, 'mining', workOf(of.s), work.spotless), workOf(of.s).ref);
		if (work.spotless) pack.news.push(words('news.craft_spotless'));
		bare.leave();
		rocks = null;
	}

	function scrape(): void {
		const work = scrapes!;
		const on = blade.sees();
		if (!on || Math.hypot(...on) > 1) return;
		const took = work.scrape(...on);
		const at = blade.place(on[0], on[1], 0.1);
		chips.floor = feet.y;
		(game.outside ? above : below).add(chips.mesh);
		chips.burst(at, DOWN, took === null ? 3 : 7, inkAt(took === null ? 'chalk' : 'moss'), 0.25);
		blade.goes([{ long: 0.06, to: () => blade.aims([on[0], on[1] - 0.25], 0.07) }]);
		if (took === null) {
			me.pitch -= 0.006;
			pack.news.push(words(work.spoilt ? 'news.moss_spoilt' : 'news.moss_nick'));
		}
		if (!work.finished && !work.spoilt) return;
		if (spends(pack, SCRAPES)) {
			// Bruised moss is no herb, but the stone is as good as ever.
			pays(game, 'mining', work.spoilt ? { ...SCRAPES, xp_reward: 0, outputs: SCRAPES.outputs?.slice(0, 1) } : SCRAPES, work.spotless);
			if (work.spotless) pack.news.push(words('news.craft_spotless'));
		}
		scrapes = null;
		blade.leave();
	}

	/** Sets the stone down before the player, to be scraped over. */
	function sets(): void {
		const way = { x: -Math.sin(me.yaw), z: -Math.cos(me.yaw) };
		const spot = { x: feet.x + way.x * 0.62, z: feet.z + way.z * 0.62 };
		const y = game.ground.ground(spot, 0.2, feet.y + 0.3);
		const out = new Vector3(-way.x, 0.75, -way.z).normalize();
		const up = UP.clone().addScaledVector(out, -out.y).normalize();
		scrapes = new Scraping(skills.level('mining'));
		blade.begin({ at: new Vector3(spot.x, y + 0.12, spot.z), out, up, half: 0.13, ahead: 0.34, over: 0.52 }, game.outside ? above : below);
	}

	return (dt) => {
		const { asks, strikes, turns } = asked(own);
		for (const k of Object.keys(rubble)) if ((rubble[k] -= dt) <= 0) delete rubble[k];
		chips.update(dt, camera.position);
		if (game.scrapes) {
			if (free(game) && feet.grounded && pack.count('mossy-stone')) sets();
			game.scrapes = false;
		}
		const near = !bare.out && !blade.out && free(game) ? nearest() : null;
		if (asks && rocks) {
			rocks = null;
			bare.leave();
		} else if (asks && scrapes) {
			scrapes = null;
			blade.leave();
		} else if (asks && near) {
			rocks = { of: near, work: new Rocking(workOf(near.s), skills.level('mining')) };
			const { x, y, z } = near.at.position;
			const out = new Vector3(feet.x - x, 0.9, feet.z - z).normalize();
			bare.begin({ at: new Vector3(x, y + R * 0.9 * near.s.size, z), out, up: UP.clone().addScaledVector(out, -out.y).normalize(), half: R * near.s.size, ahead: 0.45, over: 0.62 }, above);
			bare.holds = [0, 0.7];
		}
		if (rocks) {
			rocks.work.step(dt);
			if (strikes && bare.ready) push();
		}
		if (scrapes) {
			scrapes.step(dt);
			if (turns) scrapes.way *= -1;
			if (strikes && blade.ready) scrape();
		}
		bare.step(dt);
		blade.step(dt);
		if (!bare.out) rocks = null;
		if (!blade.out) scrapes = null;
		if (comes && (comes.left -= dt) <= 0) comes = null;
		if (game.outside)
			for (const one of all) {
				const { at, s, stone } = one;
				at.visible = Math.hypot(s.x - feet.x, s.z - feet.z) < SEEN;
				if (!at.visible) continue;
				const lean = rocks?.of === one ? rocks.work.leans * LEANS : 0;
				const way = Math.atan2(s.x - feet.x, s.z - feet.z);
				stone.visible = !rubble[known(s)] || comes?.of === one;
				stone.rotation.set(0, s.yaw, 0);
				stone.position.set(0, -R * 0.12 + Math.abs(lean) * R * 0.5, 0);
				stone.scale.setScalar(1);
				if (lean) stone.rotateOnWorldAxis(new Vector3(Math.cos(way), 0, -Math.sin(way)), lean);
				if (comes?.of === one) {
					const t = 1 - comes.left / COMES;
					const to = at.worldToLocal(camera.position.clone().add(new Vector3(0, -0.35, 0)));
					stone.position.lerp(to, t * t);
					stone.scale.setScalar(1 - 0.7 * t);
				}
			}
		if (scrapes) {
			turned.rotation.y = scrapes.turned;
			scrapes.tufts.forEach(({ round, up }, k) => {
				const r = Math.sqrt(1 - up * up);
				tufts[k].visible = !scrapes!.off[k];
				tufts[k].position.set(Math.sin(round) * r, up, Math.cos(round) * r).multiplyScalar(0.9);
				tufts[k].rotation.set(-Math.asin(up), round, 0, 'YXZ');
			});
		}
		own.at = near !== null;
		own.out = bare.out || blade.out;
		own.gauge = rocks ? { low: true, heat: 0.5 - rocks.work.swings * 0.5, band: { low: 0.72 - rocks.work.wide * 0.6, high: 1 }, done: rocks.work.far, flaws: rocks.work.flaws, shades: ['#3c3a36', '#8a9a5a', '#8a9a5a'] } : scrapes ? { low: true, heat: 0, band: { low: 0, high: 0 }, done: scrapes.done, flaws: Math.min(NICKS, scrapes.nicks) } : null;
		own.says = rocks ? [[words('keys.click'), words('prompts.stone_push')], ['E', words('prompts.craft_leave')]] : scrapes ? [[words('keys.click'), words('prompts.moss_scrape')], ['R', words('prompts.moss_turn')], ['E', words('prompts.craft_leave')]] : near ? [['E', gloss(workOf(near.s).name)]] : [];
	};
}
