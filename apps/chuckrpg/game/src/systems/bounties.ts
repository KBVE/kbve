import { Group, Mesh, Object3D, PlaneGeometry, Vector3, type BufferAttribute, type Scene, type SkinnedMesh } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { SLOTS, TOKEN, TRACK, WANT, astray, bill, brings, cellAt, fulfilled, least, many, named, pay, posts, trail, vague, yields, type Bounty, type Hunt } from '../bounty';
import { Falls, asksOf, counts, filled, many as goal, posted, signed, whom, type Contract, type Job } from '../contract';
import { asked, calm, free, learns, teaches, trade } from '../craft';
import { CELL, SPAN } from '../dungeon';
import { INN, door } from '../folk';
import { Enemy, Struck, foes, seen, targets, type Game, type System } from '../game';
import { box, inks, part } from '../gear';
import { surface } from '../psx';
import { npcdb, professiondb, questdb } from '../rows';
import { bounty, job as paid } from '../sources';
import { levelOf } from '../stairs';
import { takes as from } from '../tally';
import { footing, ground } from '../valley';
import { gloss, words } from '../words';
import { home, muster, remove, type Made } from './foes';

/** How near the board has to be, and how far off it is left, in metres, and how near the middle of the view, as a cosine. */
const NEAR = 2.2;
const LEAVES = 3;
const FACED = 0.8;
/** Where it hangs beside the inn's door, and how high its middle is, in metres. */
const BESIDE = 2.1;
const HIGH = 1.55;
/** From how far off its bills are seen to, in metres, and how far from it a captive is handed over. */
const TENDS = 45;
const HANDS = 9;
/** How near someone followed has to come into view, in metres. */
const SEEN = 17;
/** From how far off their tracks are found, how far off those the player has strayed, and how many cells of them show behind and ahead. */
const FINDS = 58;
const STRAYS = 9;
const SHOWS = [2, 9];
/** How many prints there are, how many to a cell, how far to either side of the way they lie, and how far over the floor, in metres. */
const PRINTS = 44;
const EACH = 4;
const ASIDE = 0.11;
const OVER = 0.018;
/** How often it is looked again where the tracks lie, in seconds. */
const LOOKS = 0.4;
/** How far behind a captive walks, how far apart the places are that they go by, how far off they are brought along at once, and from how far off one who gave up runs, in metres. */
const BEHIND = 1.7;
const STEP = 0.5;
const LOST = 24;
const RUNS = 26;
const REACH = 2.4;
/** How near a captive is let stand, in metres. */
const ROOM = 0.95;
/** How fast one walks on the rope at most, in metres a second. */
const PACE = 5;
/** How long one who is handed over is still seen to go, in seconds. */
const GOES = 9;

interface Captive extends Made {
	hunt: Hunt;
	rope: Mesh;
	/** The way in, once they are handed over, and for how long yet. */
	goes: { to: { x: number; z: number }[]; left: number } | null;
}

/** The bounty board at the inn, the tracks of whoever is followed, and those brought back on a rope. */
export function bounties(game: Game, scene: Scene): System {
	const { feet, hunts, pack, skills, stage } = game;
	const { camera } = stage;
	const trades = trade();
	game.trades.push(trades);
	game.keeps.push((save) => void (save.hunts = hunts.kept()));
	const map = inks();
	const plain = surface({ map, smooth: true });

	const board = new Group();
	const { inside, outside } = door(INN);
	const out = new Vector3(outside.x - inside.x, 0, outside.z - inside.z).normalize();
	const face = [1, -1].flatMap((s) => {
		const by = new Vector3(outside.x + out.z * s * BESIDE, 0, outside.z - out.x * s * BESIDE);
		by.y = ground(by) + HIGH;
		const wall = footing.struck(by.clone().addScaledVector(out, 1), by.clone().addScaledVector(out, -3));
		return wall && !wall.normal.y ? [wall] : [];
	})[0];
	const middle = face ? face.at.clone().addScaledVector(face.normal, 0.05) : new Vector3(outside.x + out.z * BESIDE, ground(outside) + HIGH, outside.z - out.x * BESIDE);
	const way = face?.normal ?? out;
	board.position.copy(middle);
	board.rotation.y = Math.atan2(way.x, way.z);
	board.add(new Mesh(frame(), plain));
	const bills = SLOTS.map((_, k) => {
		const one = new Mesh(paper(k), plain);
		one.visible = false;
		board.add(one);
		return one;
	});
	scene.add(board);

	const steps = new Mesh(prints(), surface({ map, smooth: true, tint: 0xa08c80, glow: 0.06 }));
	steps.frustumCulled = steps.visible = false;
	stage.world.add(steps);
	game.later.push(steps, ...bills);
	const flat = Float32Array.from((steps.geometry.getAttribute('position') as BufferAttribute).array);
	const corners = flat.length / 3 / PRINTS;

	/** What hangs on the board, for which day and dungeon, and the search for the next of it. */
	let hung: { day: number; seed: number; all: (Bounty | null)[]; search: ReturnType<typeof posts> | null } | null = null;
	let asks: { day: number; offers: (Bounty | Hunt | Job)[] } | null = null;
	let path: { hunt: Hunt; cells: (readonly [number, number])[]; at: number } | null = null;
	let looks = 0;
	const told = new Set<string>();
	const falls = new Falls();
	const captives: Captive[] = [];
	const crumbs: Vector3[] = [];
	const [eye, look, v] = [new Vector3(), new Vector3(), new Vector3()];

	const level = () => skills.level('shadowcraft');
	const apart = (p: Vector3) => Math.hypot(p.x - feet.x, p.y - feet.y, p.z - feet.z);
	const here = (h: Hunt) => h.seed === game.warren.seed;
	const place = (): Object3D => (game.outside ? scene : stage.world);

	/** Hangs up what the day has, a block of the dungeon at a time. */
	function hang(): void {
		const [day, { seed }] = [Math.floor(game.hours / 24), game.warren];
		if (!hung || hung.day !== day || hung.seed !== seed) hung = { day, seed, all: [], search: null };
		if (hung.all.length < SLOTS.length) {
			const { all } = hung;
			const slot = all.length;
			if (hunts.done.has(named({ seed, day, slot })) || hunts.taken.some((h) => h.seed === seed && h.day === day && h.slot === slot)) return void all.push(null);
			hung.search ??= posts(game.warren, day, all.length, (id) => !!hunts.of(seed, id) || all.some((b) => b?.id === id) || !!game.haunts?.fell(id));
			const next = hung.search.next();
			if (next.done) {
				all.push(next.value);
				hung.search = null;
			}
		}
		bills.forEach((b, k) => (b.visible = !!hung!.all[k] && !hunts.of(seed, hung!.all[k]!.id) && !hunts.done.has(named(hung!.all[k]!))));
	}

	const brought = (h: Hunt) => (h.state === 'bound' ? captives.some((c) => c.hunt === h && !c.goes && c.foe.at.distanceTo(middle) < HANDS) : pack.count(TOKEN) > 0);

	const today = () => Math.floor(game.hours / 24);
	const tally = ({ ref, had }: Contract) => ({ who: gloss(npcdb[whom(ref)].name), had, count: goal(ref) });

	/** What a hunting contract reads as on the board. */
	function terms(ref: Job): string {
		const { title, rewards } = questdb[ref];
		if (hunts.job?.ref === ref && filled(hunts.job)) return words('bounty.job.hand', { title: gloss(title), coin: rewards.currency });
		if (level() < asksOf(ref)) return words('talk.craft.low', { what: gloss(title), skill: gloss(professiondb.shadowcraft.name), level: asksOf(ref) });
		return words('bounty.job.offer', { title: gloss(title), who: gloss(npcdb[whom(ref)].name), count: goal(ref), coin: rewards.currency });
	}

	/** Takes a hunting contract on, or hands in the one that is carried. */
	function sign(ref: Job): void {
		const { job } = hunts;
		const { description, rewards, title } = questdb[ref];
		if (job && !filled(job)) return offer(words('bounty.job.held', tally(job)));
		if (job) {
			hunts.settle();
			from(paid(job, today()), () => {
				pack.add('coin', rewards.currency);
				learns(game, rewards.xp_skill_ref, rewards.xp);
			});
			pack.news.push(words('bounty.paid', { name: gloss(title), coin: rewards.currency }));
			return offer();
		}
		if (level() < asksOf(ref)) return offer(words('talk.craft.too_low', { skill: gloss(professiondb.shadowcraft.name), level: asksOf(ref) }));
		hunts.job = { ref, day: asks?.day ?? today(), had: 0 };
		offer(gloss(description));
	}

	/** Counts those who fall near the player to the contract that is carried. */
	function tallies(): void {
		const fell = falls.update(targets(game).map((e) => Struck[e]), feet);
		const { job } = hunts;
		if (!job) return;
		for (const kind of fell) if (counts(job, kind)) pack.news.push(filled(job) ? words('bounty.job.met', { title: gloss(questdb[job.ref].title) }) : words('bounty.job.tally', tally(job)));
	}

	function offer(line?: string): void {
		const back = hunts.taken.filter((h) => here(h) && fulfilled(h) && brought(h));
		const open = (hung?.all ?? []).filter((b): b is Bounty => !!b && !hunts.of(b.seed, b.id) && !hunts.done.has(named(b)));
		const { job } = hunts;
		const jobs = job ? (filled(job) ? [job.ref] : []) : posted(today()).filter((j) => !hunts.done.has(signed(j, today())));
		asks = { day: today(), offers: [...back, ...open, ...jobs] };
		trades.talk = {
			name: words('bounty.board'),
			line: line ?? (job && !filled(job) ? words('bounty.job.held', tally(job)) : asks.offers.length ? words('bounty.line') : words('bounty.none')),
			choices: [
				...asks.offers.map((b, k): [string, string] => {
					if (typeof b === 'string') return [String(k + 1), terms(b)];
					if ('state' in b) return [String(k + 1), words('bounty.hand', { name: b.name, coin: pay(b, b.state) })];
					const what = words('bounty.offer', { name: b.name, want: words(WANT[b.want]), coin: b.want === 'alive' ? pay(b, 'bound') : b.coin });
					return [String(k + 1), level() < least(b) ? words('talk.craft.low', { what: b.name, skill: gloss(professiondb.shadowcraft.name), level: least(b) }) : what];
				}),
				['E', words('talk.leave')],
			],
		};
	}

	function choose(n: number): void {
		const b = asks?.offers[n];
		if (!b) return;
		if (typeof b === 'string') return sign(b);
		if ('state' in b) return hand(b);
		if (level() < least(b)) return offer(words('talk.craft.too_low', { skill: gloss(professiondb.shadowcraft.name), level: least(b) }));
		if (hunts.taken.length >= many(level(), professiondb.shadowcraft.unlocks)) return offer(words('bounty.full'));
		hunts.take(b);
		offer(bill(b));
	}

	function hand(h: Hunt): void {
		if (h.state === 'bound') {
			const one = captives.find((c) => c.hunt === h);
			if (one) one.goes = { to: [outside, inside], left: GOES };
		} else if (!pack.take(TOKEN)) return;
		const coin = pay(h, h.state);
		from(bounty(h, today()), () => {
			pack.add('coin', coin);
			learns(game, 'shadowcraft', teaches(brings(h.state), level(), false));
		});
		pack.news.push(words('bounty.paid', { name: h.name, coin }));
		hunts.drop(h, true);
		offer();
	}

	const lose = (h: Hunt) => {
		pack.news.push(words('bounty.lost', { name: h.name }));
		hunts.drop(h, true);
	};

	function sight(h: Hunt): void {
		if (h.state !== 'tracked') return;
		h.state = 'seen';
		pack.news.push(words('bounty.seen', { name: h.name }));
		learns(game, 'shadowcraft', teaches(TRACK, level(), false));
	}

	/** What has become of those the player is after, in the dungeon. */
	function follows(): void {
		for (const h of [...hunts.taken]) {
			if (!here(h) || fulfilled(h) || h.state === 'yields') continue;
			const e = foes(game).find((e) => home(e) === h.id);
			if (e === undefined) {
				if (game.haunts?.fell(h.id)) lose(h);
				continue;
			}
			const foe = Enemy[e];
			if (foe.fallen) {
				if (h.state === 'dead') continue;
				sight(h);
				if (h.want === 'alive') lose(h);
				else {
					h.state = 'dead';
					pack.news.push(words('bounty.down', { name: h.name }));
				}
				continue;
			}
			const to = v.copy(foe.middle).sub(eye);
			if (h.state === 'tracked' && to.length() < SEEN && to.normalize().dot(look) > FACED && seen(game, foe.middle)) sight(h);
			if (h.state === 'seen' && yields(h, foe.hurt, level())) takes(h, e);
		}
	}

	/** Has one who gives up stand there, out of the fight. For everyone else they are as good as dead. */
	function takes(h: Hunt, e: number): void {
		Enemy[e].told?.('chest', 99, Enemy[e].gone, new Vector3(), 0);
		const who = remove(game, e);
		game.haunts?.leave(who, true);
		h.state = 'yields';
		pack.news.push(words('bounty.yields', { name: h.name }));
		captives.push(embody(h, who));
	}

	function embody(hunt: Hunt, who: Parameters<typeof muster>[1]): Captive {
		const made = muster(game, who);
		const rope = new Mesh(part(box(0.012, 0.012, 1), 'linen', [0, 0, 0.5]), plain);
		rope.frustumCulled = false;
		stage.world.add(rope);
		const one = { ...made, hunt, rope, goes: null };
		if (game.outside) moves(one);
		return one;
	}

	/** Takes a captive with all they wear to where the player is. */
	function moves({ foe, rope }: Captive): void {
		const { skeleton } = foe.figure.getObjectByProperty('isSkinnedMesh', true) as SkinnedMesh;
		const from = foe.figure.parent;
		if (from && from !== place()) for (const o of from.children.filter((o) => o === foe.figure || (o as SkinnedMesh).skeleton === skeleton)) place().add(o);
		place().add(rope);
		foe.level = game.ground;
	}

	function frees(c: Captive): void {
		captives.splice(captives.indexOf(c), 1);
		c.rope.removeFromParent();
		c.rope.geometry.dispose();
		c.body.dispose();
		c.foe.dispose();
	}

	/** Has each captive walk where the player went. */
	function leads(dt: number): void {
		for (const h of hunts.taken) if (h.state === 'bound' && here(h) && !captives.some((c) => c.hunt === h)) captives.push(embody(h, { id: h.id, kind: 'bandit', at: { x: feet.x + Math.sin(game.me.yaw), z: feet.z + Math.cos(game.me.yaw) }, yaw: game.me.yaw, gone: 0 }));
		const [last] = crumbs.slice(-1);
		if (last && apart(last) > STEP * 8) crumbs.length = 0;
		if (!crumbs.length || apart(crumbs[crumbs.length - 1]) > STEP) crumbs.push(new Vector3(feet.x, feet.y, feet.z));
		if (crumbs.length > 120) crumbs.shift();
		captives.slice().forEach((c, n) => {
			const { foe, hunt, goes } = c;
			const far = Math.hypot(foe.at.x - feet.x, foe.at.z - feet.z);
			if (goes) {
				const [to] = goes.to;
				if ((goes.left -= dt) <= 0 || !to || !game.outside) return frees(c);
				v.set(to.x - foe.at.x, 0, to.z - foe.at.z);
				if (v.length() < 0.4) goes.to.shift();
				foe.level = { ...game.ground, collide: () => {} };
				foe.walk(v.clone().normalize(), 1.7);
			} else if (hunt.state === 'yields') {
				if (far > RUNS || game.outside) {
					frees(c);
					return lose(hunt);
				}
				foe.face(eye);
			} else {
				if (foe.figure.parent !== place() || far > LOST || Math.abs(foe.at.y - feet.y) > 6) {
					moves(c);
					const by = new Vector3(feet.x + Math.sin(game.me.yaw) * 1.2, feet.y, feet.z + Math.cos(game.me.yaw) * 1.2);
					game.ground.collide(by, 0.3, feet.y);
					foe.at.copy(by).setY(game.ground.ground(by, 0.3, feet.y));
				}
				const after = BEHIND + n * 1.1;
				// The furthest on of the places the player went by that can be walked to from here, which is the nearest but those behind.
				let near = 0;
				crumbs.forEach((p, k) => p.distanceToSquared(foe.at) <= crumbs[near].distanceToSquared(foe.at) + 0.01 && (near = k));
				const to = crumbs[Math.min(crumbs.length - 1, near + 2)];
				if (far > after && to) {
					v.set(to.x - foe.at.x, 0, to.z - foe.at.z);
					if (v.lengthSq() < 0.01) v.set(feet.x - foe.at.x, 0, feet.z - foe.at.z);
					foe.walk(v.clone().normalize(), Math.min(PACE, 1.2 + (far - after) * 2.2));
				} else {
					foe.face(eye);
					if (far < ROOM) {
						const [x, z] = far > 0.01 ? [(foe.at.x - feet.x) / far, (foe.at.z - feet.z) / far] : [Math.sin(game.me.yaw), Math.cos(game.me.yaw)];
						foe.at.x = feet.x + x * ROOM;
						foe.at.z = feet.z + z * ROOM;
						game.ground.collide(foe.at, 0.3, foe.at.y);
					}
				}
			}
			foe.reins(...hands(foe, hunt.state === 'yields'));
			foe.update(dt, foe.whom([eye]));
			const ties = hunt.state === 'bound' && !goes;
			c.rope.visible = ties;
			if (!ties) return;
			const wrists = c.rope.position.copy(tied);
			const fist = v.set(feet.x, feet.y + 0.95, feet.z);
			c.rope.scale.z = wrists.distanceTo(fist);
			c.rope.lookAt(fist);
		});
	}

	const [left, right, tied] = [new Vector3(), new Vector3(), new Vector3()];
	/** Where the hands go of one who gives up, which is over their shoulders, or of one who is bound: together before the belt. */
	function hands({ at, middle, figure }: Captive['foe'], up: boolean): [Vector3, Vector3] {
		const [sin, cos] = [Math.sin(figure.rotation.y), Math.cos(figure.rotation.y)];
		const by = (out: Vector3, side: number, high: number, on: number) => out.set(at.x + cos * side + sin * on, at.y + high, at.z - sin * side + cos * on);
		const tall = Math.max(0.8, middle.y - at.y);
		by(tied, 0, tall * 0.95, 0.27);
		return up ? [by(left, 0.34, tall * 1.62, 0.12), by(right, -0.34, tall * 1.62, 0.12)] : [by(left, 0.045, tall * 0.95, 0.24), by(right, -0.045, tall * 0.95, 0.24)];
	}

	/** Lays the tracks of whoever is near on the floor about the player. */
	function tracks(dt: number): void {
		if ((looks -= dt) > 0) return;
		looks = LOOKS;
		const at = (h: Hunt) => {
			const e = foes(game).find((e) => home(e) === h.id);
			return e === undefined ? h.at : Enemy[e].at;
		};
		const floor = levelOf(Math.floor(feet.x / SPAN));
		const near = hunts.taken.filter((h) => here(h) && (h.state === 'tracked' || h.state === 'seen') && levelOf(Math.floor(h.at.x / SPAN)) === floor).map((h) => ({ h, far: Math.hypot(at(h).x - feet.x, at(h).z - feet.z) })).sort((a, b) => a.far - b.far)[0];
		if (!near || near.far > FINDS) {
			path = null;
			steps.visible = false;
			return;
		}
		const off = (c: readonly [number, number]) => Math.hypot((c[0] + 0.5) * CELL - feet.x, (c[1] + 0.5) * CELL - feet.z);
		const nearest = path?.hunt === near.h ? path.cells.reduce((best, c, k) => (off(c) < off(path!.cells[best]) ? k : best), 0) : 0;
		if (path?.hunt === near.h && off(path.cells[nearest]) < STRAYS) {
			if (path.at === nearest) return;
			path.at = nearest;
		} else {
			const cells = trail(game.warren.open, cellAt(feet), cellAt(at(near.h)));
			path = cells && { hunt: near.h, cells, at: 0 };
			steps.visible = !!cells;
			if (!path) return;
			if (!told.has(near.h.id)) pack.news.push(words('bounty.trail', { name: near.h.name }));
			told.add(near.h.id);
		}
		lay(path.cells, path.at);
	}

	function lay(cells: readonly (readonly [number, number])[], at: number): void {
		const position = steps.geometry.getAttribute('position') as BufferAttribute;
		const first = Math.max(0, at - SHOWS[0]);
		const middle = (k: number) => {
			const [x, z] = cells[Math.max(0, Math.min(cells.length - 1, k))];
			// They wander a little, but the same way each time.
			return { x: (x + 0.5 + 0.18 * Math.sin(x * 2.1 + z * 3.7)) * CELL, z: (z + 0.5 + 0.18 * Math.sin(x * 4.3 + z * 1.9)) * CELL };
		};
		for (let n = 0; n < PRINTS; n++) {
			const s = first + n / EACH;
			const k = Math.floor(s);
			const gone = s > cells.length - 1 || k > at + SHOWS[1];
			const [a, b] = [middle(k), middle(k + 1)];
			const yaw = Math.atan2(b.x - a.x, b.z - a.z);
			const side = (k * EACH + n) % 2 ? ASIDE : -ASIDE;
			const [x, z] = [a.x + (b.x - a.x) * (s - k) + Math.cos(yaw) * side, a.z + (b.z - a.z) * (s - k) - Math.sin(yaw) * side];
			const y = gone ? -99 : game.ground.ground({ x, z }, 0, feet.y) + OVER;
			for (let c = n * corners; c < (n + 1) * corners; c++) {
				const [px, pz] = [flat[c * 3], flat[c * 3 + 2]];
				position.setXYZ(c, x + px * Math.cos(yaw) + pz * Math.sin(yaw), y, z - px * Math.sin(yaw) + pz * Math.cos(yaw));
			}
		}
		position.needsUpdate = true;
	}

	return (dt) => {
		const pressed = asked(trades);
		camera.getWorldPosition(eye);
		camera.getWorldDirection(look);
		game.scents = [];
		tallies();
		const far = game.outside ? middle.distanceTo(eye) : Infinity;
		if (far < TENDS) hang();
		if (!game.outside) {
			follows();
			tracks(dt);
			const [floor, l] = [levelOf(Math.floor(feet.x / SPAN)), level()];
			for (const h of hunts.taken) {
				if (!here(h) || (h.state !== 'tracked' && h.state !== 'seen') || levelOf(Math.floor(h.at.x / SPAN)) !== floor) continue;
				const off = Math.atan2(h.at.x - feet.x, h.at.z - feet.z) + astray(h, l);
				game.scents.push({ dx: Math.sin(off), dz: Math.cos(off), wide: vague(l) });
			}
		}
		leads(dt);
		const gives = calm(game) ? captives.find((c) => c.hunt.state === 'yields' && apart(c.foe.at) < REACH && v.copy(c.foe.middle).sub(eye).normalize().dot(look) > FACED) : undefined;
		const reads = !gives && far < NEAR && calm(game) && v.copy(middle).sub(eye).normalize().dot(look) > FACED;
		trades.at = !asks && (!!gives || reads);
		if (asks) {
			if (pressed.asks || !free(game) || far > LEAVES) asks = trades.talk = null;
			else if (pressed.answers) choose(pressed.answers - 1);
		} else if (pressed.asks && gives) {
			gives.hunt.state = 'bound';
			pack.news.push(words('bounty.bound', { name: gives.hunt.name }));
		} else if (pressed.asks && reads && free(game)) offer();
		trades.says = gives ? [['E', words('bounty.bind', { name: gives.hunt.name })]] : reads ? [['E', words('bounty.use')]] : [];
	};
}

/** Boards in a frame, a metre and a bit wide, about their middle. */
function frame(): Mesh['geometry'] {
	return mergeGeometries([
		...[-0.27, 0, 0.27].map((y, k) => part(box(1.24, 0.262, 0.03), k % 2 ? 'cork' : 'yew', [0, y, 0])),
		...[-1, 1].flatMap((s) => [part(box(1.36, 0.06, 0.06), 'hide', [0, s * 0.43, 0.01]), part(box(0.06, 0.92, 0.06), 'hide', [s * 0.65, 0, 0.01])]),
		part(box(1.5, 0.03, 0.2), 'yew', [0, 0.49, 0.06], [0.3, 0, 0]),
	])!;
}

/** The bill that hangs in one place of the board: a face and lines under it. */
function paper(k: number): Mesh['geometry'] {
	const [x, y, turn] = [-0.45 + k * 0.3, k % 2 ? -0.05 : 0.04, [0.05, -0.07, 0.03, -0.04][k]];
	const on = (w: number, h: number, dx: number, dy: number, dz: number, ink: Parameters<typeof part>[1]) => part(box(w, h, 0.004), ink, [x + dx * Math.cos(turn) - dy * Math.sin(turn), y + dx * Math.sin(turn) + dy * Math.cos(turn), 0.02 + dz], [0, 0, turn]);
	return mergeGeometries([on(0.23, 0.36, 0, 0, 0, 'linen'), on(0.1, 0.12, 0, 0.06, 0.003, 'crumb'), on(0.12, 0.04, 0, 0.125, 0.005, 'hide'), ...[-1, 1].map((s) => on(0.016, 0.014, s * 0.022, 0.07, 0.006, 'dark')), on(0.05, 0.008, 0, 0.03, 0.006, 'dark'), on(0.18, 0.022, 0, -0.045, 0.003, 'dark'), ...[0, 1, 2].map((n) => on(0.16 - n * 0.03, 0.008, 0, -0.085 - n * 0.025, 0.003, 'hide')), on(0.018, 0.018, 0, 0.165, 0.008, 'iron')])!;
}

/** The prints of two feet, over and over, each flat on the ground with its toe to +z; a drop of blood beside some. */
function prints(): Mesh['geometry'] {
	const flat = (w: number, long: number, x: number, z: number, ink: Parameters<typeof part>[1]) => part(new PlaneGeometry(w, long).rotateX(-Math.PI / 2), ink, [x, 0, z]);
	const drop = (n: number) => (n % 4 ? flat(0.001, 0.001, 0, 0, 'red') : flat(0.04, 0.05, 0.12, 0.03 * (n % 5), 'red'));
	return mergeGeometries(Array.from({ length: PRINTS }, (_, n) => [flat(0.085, 0.06, 0, 0.115, n % 3 ? 'hide' : 'red'), flat(0.095, 0.08, 0, 0.045, n % 3 ? 'hide' : 'red'), flat(0.065, 0.075, 0, -0.075, 'hide'), drop(n)]).flat())!;
}
