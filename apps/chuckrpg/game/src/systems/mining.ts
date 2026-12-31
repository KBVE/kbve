import { CircleGeometry, Mesh, Object3D, Quaternion, Vector3, type Scene, type Texture } from 'three';
import type { Triple } from '../arms';
import { Course } from '../course';
import { teaches } from '../craft';
import type { Game, System } from '../game';
import { cracks, nugget } from '../cracks';
import { INKED, PICK, inkAt, inks, part, pickaxe } from '../gear';
import { DRAWS, HIP, SHEATHES, wielding, type Aim } from '../moves';
import { axes, face } from '../outcrop';
import { nameFor, type Ref } from '../pack';
import { surface } from '../psx';
import { Shards } from '../shards';
import { action, needs } from '../skill';
import { Tile } from '../room';
import { veined } from '../sources';
import { takes } from '../tally';
import { LOOKS, Working, aimed, best, blows, decoys, deep, dents, frees, glints, heart, ringing, rings, seam, type Vein } from '../vein';
import { gloss, words } from '../words';
import { SEEN, type Dug, type Ores } from './ores';

/** How near the eye a face has to be to be worked, in metres, and how far off the player can go from one before the pick is put away. */
const REACH = 1.5;
const LEAVES = 3.6;
/** How long each part takes, in seconds: the sword to the hip, the hand over the shoulder and down with the pick, and the blow: up, down onto the face, held there, and back. */
const TAKES = { shoulder: 0.32, ready: 0.3, raise: 0.3, blow: 0.1, stay: 0.08, back: 0.26, hip: 0.22, chop: 0.16 };
/** How long a bitten place stays open for the next blow, in seconds. */
const OPEN = 1.6;
/** How long the cracks of a blow take to run, and freed ore to come to the hand, in seconds. */
const RUNS = 0.16;
const FLIES = 0.5;
/** How many pieces of ore can be on their way at once. */
const PIECES = 6;
/** How far a blow tips the view, in radians, and how quickly it is level again, per second. */
const JARS = { bites: 0.008, frees: 0.016, spent: 0.004, glances: 0.02 };
const STEADIES = 14;
/** How far back over the shoulder rock that does not give throws the pick, in radians. */
const THROWN = 0.45;
/** Where a blow lands best, ahead of the eye and below it, and the most the player leans in, back, and stoops to bring it there, in metres. */
const SPARE = { ahead: 0.75, down: 0.2 };
const MOST = { leans: 0.7, back: 0.35, sink: 1.1 };
/** How quickly the body comes to its stance, per second. */
const SETTLES = 10;
/** The pick held up before the chest, and the hand over the shoulder where it is slung. */
const READY = wielding([0.2, -0.22, -0.4], [-0.55, 0.6, -0.45], [0, 0.4, -1]);
const SLUNG = wielding([0.2, 0.1, 0.02], [-0.25, 0.55, 0.8], [0, 1, 0]);
/** As a blow lands the point goes into the rock a little downward, and the haft stands up from the fist, leaning in toward the middle. */
const DOWNWARD = 0.35;
const UPRIGHT = new Vector3(-0.25, 1, 0);
/** How far the pick swings back over the shoulder before a full blow, and before another into a bitten place, and how far out to the side the swing leans at its fullest, so the arm goes up beside the head rather than before the eyes, in radians. */
const BACK = { full: 1.5, chop: 0.6, out: 0.8 };

/** Where the hand is as a blow lands, and the axis through the shoulder it swings about. */
interface Swing {
	aim: Aim;
	about: Vector3;
	into: Vector3;
	shoulder: Vector3;
}

/** The pick, and how it works veins of ore along their seams. */
export function mining(game: Game, scene: Scene, ores: Ores): System {
	const { feet, hands, legs, pack, shield, skills, stage } = game;
	const { camera } = stage;
	const { right } = hands;
	const map = (game.stuff.uniforms.map.value as Texture) ?? undefined;
	const { ink } = ores;
	const bright = surface({ map: inks(), smooth: true, shine: 0.25 });
	const glint = new Mesh(part(new CircleGeometry(0.03, 8), 'linen'), bright);
	glint.visible = false;
	scene.add(glint);
	const chips = new Shards(map);
	const flecks = new Shards(inks(), INKED);
	scene.add(chips.mesh, flecks.mesh);
	const pieces = Array.from({ length: PIECES }, () => {
		const mesh = new Mesh(undefined, ink('gather-coal'));
		mesh.visible = false;
		scene.add(mesh);
		return { mesh, from: new Vector3(), left: 0, waits: 0 };
	});
	let piece = 0;
	const picks = { pickaxe: pickaxe('rust'), 'bronze-pickaxe': pickaxe('crust'), 'iron-pickaxe': pickaxe('steel'), 'crystal-pickaxe': pickaxe('crystal'), 'diamond-pickaxe': pickaxe('diamond') };
	const carried = () => best((ref) => pack.tool(ref) !== undefined);
	const pick = new Mesh(picks.pickaxe, surface({ map: inks(), smooth: true, place: camera.matrixWorld }));
	pick.position.y = -PICK.held;
	pick.visible = false;
	pick.frustumCulled = false;
	pick.renderOrder = -2;
	right.grip.add(pick);
	game.later.push(pick, glint, chips.mesh, flecks.mesh);

	let salts = 0;
	/** How long the place being bitten into stays open, and how far the player leans in and stoops for the blow. */
	let open = 0;
	/** The rock the last blow's cracks are still running in, and how far they have, 0 to 1. */
	let runs: { d: Dug; grown: number } | null = null;
	/** How far the view is tipped by the last blow, and whether that glanced off. */
	let jarred = 0;
	let thrown = false;
	const stance = { leans: 0, sink: 0, to: { leans: 0, sink: 0 } };
	/** Where the eye stays on as the stance changes, so that what was aimed at still is. */
	let anchor: Vector3 | null = null;
	/** The vein the pick is at, what the hand is doing, and whether the sword is to be drawn again after. */
	let at: { d: Dug; course: Course | null; leaving: boolean; drawn: boolean; ready: boolean } | null = null;
	const mine = { aim: (): Aim => at?.course?.aim ?? right.aim(READY), out: 0 };

	/** The fist out toward a place on the face, so that the pick's head comes down on it. */
	const point = new Object3D();
	point.position.set(0, PICK.head - 0.01, -0.225);
	pick.add(point);
	const got = new Vector3();
	const bones: Object3D[] = [];
	game.own.traverse((o) => bones.push(o));
	const kept = bones.map(() => new Quaternion());
	const blow = (there: Vector3): Swing => {
		// Posing the arm to find the blow leaves it so, and this frame is drawn as it stands.
		bones.forEach((b, k) => kept[k].copy(b.quaternion));
		const swing = fit(there);
		bones.forEach((b, k) => b.quaternion.copy(kept[k]));
		return swing;
	};
	/** The blow that brings the point down into a place before the eye, and how it turns back over the shoulder: held as a hammer is, the haft upright across the fist and the point on along the knuckles, the hand moved by however far the point is seen to miss, until it does not. */
	const fit = (there: Vector3): Swing => {
		const { shoulder } = right;
		const arm = right.reach * 0.95;
		const into = there.clone().normalize().add(new Vector3(0, -DOWNWARD, 0)).normalize();
		const up = UPRIGHT.clone().addScaledVector(into, -UPRIGHT.dot(into)).normalize();
		const fist = there.clone().addScaledVector(up, -(PICK.head - PICK.held)).addScaledVector(into, -0.2);
		const posed = () => right.aim(wielding(fist.toArray() as Triple, up.toArray() as Triple, into.toArray() as Triple));
		for (let k = 0; k < 10; k++) {
			const aim = posed();
			right.apply(aim.at, aim.turn, aim.curl);
			point.updateWorldMatrix(true, false);
			point.getWorldPosition(got);
			fist.add(there.clone().sub(got)).sub(shoulder).clampLength(0, arm).add(shoulder);
		}
		return { aim: posed(), about: into.clone().cross(up), into, shoulder: shoulder.clone() };
	};
	/** A blow's landing, turned back about the shoulder by `back`. */
	const swung = ({ aim, about, into, shoulder }: Swing, back: number): Aim => {
		const q = new Quaternion().setFromAxisAngle(into, (BACK.out * back) / BACK.full).multiply(new Quaternion().setFromAxisAngle(about, back));
		return { ...aim, at: aim.at.clone().sub(shoulder).applyQuaternion(q).add(shoulder), turn: q.multiply(aim.turn) };
	};
	const posed = (p: typeof READY) => () => right.aim(p);

	/** Draws a seam's cracks as they are now. */
	const lift = (d: Dug) => {
		d.seam.geometry.dispose();
		d.seam.geometry = cracks(d.rock, d.work!, runs?.d === d ? runs.grown : 1);
		d.seam.visible = true;
	};

	function begin(d: Dug): void {
		const a = action('mining', d.v.ore);
		const level = skills.level('mining');
		if (level < a.required_level) return void pack.news.push(words('news.mining_low', { level: a.required_level }));
		const has = carried();
		if (!has) return void pack.news.push(words('news.no_pick'));
		pick.geometry = picks[has];
		game.blocking = false;
		const drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		const steps = [
			...(drawn ? [{ long: SHEATHES, to: () => right.aim(hands.hip), does: () => void (shield.sheathed = true) }] : []),
			{ long: TAKES.shoulder, to: posed(SLUNG), does: () => void (pick.visible = true) },
			{ long: TAKES.ready, to: posed(READY), does: () => at && (at.ready = true) },
		];
		at = { d, course: new Course(steps), leaving: false, drawn, ready: false };
		open = 0;
		hands.works = mine;
	}

	function leave(): void {
		if (!at || at.leaving) return;
		at.leaving = true;
		stance.to = { leans: 0, sink: 0 };
		if (open && at.d.work) closed(at.d);
		open = 0;
		at.ready = false;
		const { drawn } = at;
		const was = mine.aim();
		at.course = new Course([
			{ long: 0, to: () => was },
			{ long: TAKES.shoulder, to: posed(SLUNG), does: () => void (pick.visible = false) },
			...(drawn && pack.sword ? [{ long: TAKES.hip, to: () => right.aim(hands.hip), does: () => void (shield.sheathed = false) }, { long: DRAWS }] : [{ long: TAKES.back }]),
		]);
	}

	function strike(): void {
		if (!at?.ready) return;
		const { d } = at;
		const { v } = d;
		const spot = game.dig.at && ores.all[game.dig.at.i] === d ? { u: game.dig.at.u, h: game.dig.at.h } : null;
		const there = spot ? face(v, spot.u, spot.h) : null;
		at.ready = false;
		if (!there) return;
		const rang = open > 0 && rings(OPEN - open);
		thrown = false;
		lean(there);
		// Seen from where the stance will have brought the eye, still looking at the place.
		const ahead = new Vector3(-Math.sin(game.me.yaw), 0, -Math.cos(game.me.yaw));
		const eye = camera.position.clone().addScaledVector(ahead, stance.to.leans - stance.leans).add(new Vector3(0, stance.sink - stance.to.sink, 0));
		const swing = blow(new Vector3(0, 0, -there.distanceTo(eye)));
		const was = mine.aim();
		const back = open ? BACK.chop : BACK.full;
		// Into a place already bitten the pick is only lifted a little and brought down again.
		at.course = new Course([
			...(open ? [{ long: 0, to: () => was }, { long: TAKES.chop, to: () => swung(swing, back) }] : [{ long: 0, to: posed(READY) }, { long: TAKES.raise, to: () => swung(swing, back) }]),
			{ long: TAKES.blow / 2, to: () => swung(swing, back / 2) },
			{ long: TAKES.blow / 2, to: () => swing.aim, does: () => spot && landed(d, spot.u, spot.h, rang) },
			{ long: TAKES.stay, to: () => (thrown ? swung(swing, THROWN) : swing.aim) },
			{ long: open ? TAKES.chop : TAKES.back, to: open ? () => swung(swing, back) : posed(READY), does: () => at && !at.leaving && (at.ready = true) },
		]);
	}

	function lean(there: Vector3): void {
		anchor = there.clone();
		const ahead = Math.hypot(there.x - feet.x, there.z - feet.z);
		const down = camera.position.y + stance.sink - there.y;
		stance.to = { leans: Math.min(MOST.leans, Math.max(-MOST.back, ahead - SPARE.ahead)), sink: Math.min(MOST.sink, Math.max(0, down - SPARE.down)) };
	}

	/** Sends a piece of ore from its place in the rock to the hand, `waits` seconds from now. */
	function fly(v: Vein, from: Vector3, waits: number): void {
		const { ink: of, bright, form } = LOOKS[v.ore];
		const p = pieces[piece++ % PIECES];
		p.mesh.material = ink(v.ore);
		p.mesh.geometry.dispose();
		p.mesh.geometry = nugget(0.034, of, bright, piece, form);
		p.from.copy(from);
		[p.left, p.waits] = [FLIES, waits];
	}

	/** A blow on the face, where the seam opens next or not, at a place that `rang` or did not. */
	function landed(d: Dug, u: number, h: number, rang: boolean): void {
		const { rock, v } = d;
		const work = d.work!;
		const a = action('mining', v.ore);
		const level = skills.level('mining');
		const { out } = axes(v);
		const there = rock.on(u, h);
		const fooled = work.fooled(u, h);
		const bit = work.bit;
		const has = carried();
		const hit = work.strike(u, h, rang, has ?? undefined);
		const right = hit !== 'glances';
		thrown = hit === 'glances';
		game.me.pitch -= JARS[hit];
		jarred += JARS[hit];
		chips.floor = flecks.floor = v.foot;
		chips.burst(there, out, hit === 'frees' ? 18 : hit === 'bites' ? 6 + 3 * (work.bit - bit) : 4, Tile.rock, 0.5);
		if (hit === 'frees' || hit === 'bites' || fooled) flecks.burst(there, out, hit === 'frees' ? 10 : rang ? 7 : 3, inkAt(fooled ? 'gold' : LOOKS[v.ore].ink), 0.45);
		const tool = has && pack.tool(has);
		const much = dents(a, level, right);
		const whole = !tool || pack.dent(tool, Math.floor(much) + (Math.random() < much % 1 ? 1 : 0));
		const first = hit === 'bites' && !open;
		if (hit !== 'spent') open = hit === 'bites' ? OPEN : 0;
		const from = veined(v, game.seed);
		const gives = (all: { ref: string; count: number }[]) => {
			for (const { ref, count } of all) if (pack.add(ref as Ref, count)) pack.news.push(words('news.no_room', { item: nameFor(ref) }));
		};
		if (first && !work.done) pack.news.push(words('news.bites'));
		const { spotless } = work;
		if (hit === 'frees') {
			const gain = () => skills.gain('mining', spotless ? a.xp_reward * 2 : a.xp_reward);
			// The zone has a vein teach nothing to one who has outgrown its ore.
			const learns = teaches(a, level, false) > 0;
			ores.yields(d, () => {
				const taught = takes(
					from,
					() => {
						gives(frees(a, level, Math.random));
						return learns ? gain() : null;
					},
					v.ore,
				);
				fly(v, there, 0);
				const rose = learns ? taught : gain();
				if (rose !== null) pack.news.push(words('news.mining_rose', { level: rose }));
				if (spotless) takes(from, () => gives(heart(a, Math.random)), v.ore);
			});
		} else if (!right) pack.news.push(words(work.crumbled ? 'news.vein_crumbles' : fooled ? 'news.fools_gold' : 'news.glances'));
		if (work.crumbled) ores.yields(d, () => takes(from, () => gives([{ ref: 'stone', count: 1 }]), v.ore));
		if (spotless) {
			work.seam.path.forEach(([pu, ph], k) => {
				const at = face(v, pu, ph);
				chips.burst(at, out, 8, Tile.rock, 0.8);
				flecks.burst(at, out, 6, inkAt(LOOKS[v.ore].ink), 0.6);
				if (k < 2) fly(v, at, 0.15 + k * 0.12);
			});
		} else if (work.crumbled) for (const s of [-0.4, 0, 0.4]) chips.burst(face(v, s, v.high * 0.7), out, 14, Tile.rock);
		if (work.finished) pack.news.push(words(work.spotless ? 'news.vein_splits' : 'news.vein_worked'));
		rock.carve(work.pits, work.crumbled, work.split);
		if (work.finished || work.crumbled) {
			d.gone = true;
			ores.works(d);
			runs = null;
			lift(d);
			d.seam.visible = !work.crumbled;
			d.work = null;
			leave();
		} else {
			runs = { d, grown: 0 };
			lift(d);
		}
		if (!whole) leave();
	}

	/** The place being bitten into closes, the rock whole there again. */
	function closed(d: Dug): void {
		open = 0;
		d.work!.closes();
		d.rock.carve(d.work!.pits);
		lift(d);
	}

	/** One is worked out by another, or was before it was come to. */
	function fell(d: Dug): void {
		d.gone = true;
		if (at?.d === d && !at.leaving) {
			leave();
			pack.news.push(words('news.vein_worked'));
		}
		if (runs?.d === d) runs = null;
		d.work = null;
		d.seam.visible = false;
		d.rock.carve([], true);
	}

	const hand = new Vector3();
	const look = new Vector3();
	return (dt, now) => {
		const { dig } = game;
		const asks = dig.asks;
		const strikes = dig.strikes;
		dig.asks = dig.strikes = false;
		ores.update(dt, now);
		chips.update(dt, camera.position);
		flecks.update(dt, camera.position);
		if (runs) {
			runs.grown = Math.min(1, runs.grown + dt / RUNS);
			lift(runs.d);
			if (runs.grown === 1) runs = null;
		}
		if (jarred) {
			const back = jarred < 1e-4 ? jarred : jarred * (1 - Math.exp(-dt * STEADIES));
			jarred -= back;
			game.me.pitch += back;
		}
		for (const p of pieces) {
			p.waits = Math.max(0, p.waits - dt);
			if (!p.waits) p.left = Math.max(0, p.left - dt);
			p.mesh.visible = p.left > 0 && !p.waits;
			if (!p.mesh.visible) continue;
			const t = 1 - p.left / FLIES;
			// It drops out of the rock first, then comes to below the eye.
			camera.getWorldDirection(hand).multiplyScalar(0.35).add(camera.position).setY(camera.position.y - 0.45);
			p.mesh.position.copy(p.from).lerp(hand, t * t);
			p.mesh.position.y += Math.sin(t * Math.PI) * 0.12;
			p.mesh.rotation.set(t * 5, t * 7, 0);
		}
		for (const d of ores.all) {
			const { v } = d;
			const spent = ores.spent(d);
			if (spent && !d.gone) fell(d);
			if (spent) continue;
			if (d.gone) {
				d.gone = false;
				d.rock.carve([]);
			}
			if (d.work || Math.hypot(v.x - feet.x, v.z - feet.z) > SEEN) continue;
			const a = action('mining', v.ore);
			d.work = new Working(seam(v, blows(a), decoys(a, skills.level('mining')), salts++), deep(a));
			lift(d);
		}
		const free = !at && game.awake && !game.menu && game.life.dead === null && !game.rides && !game.carries && !hands.touch && !hands.holding && !hands.gathers && !hands.works && !hands.move && !game.swapping;
		camera.getWorldDirection(look);
		dig.at = free || (at && !at.leaving) ? aimed(camera.position, look, ores.all.map((d) => d.v), REACH, (i) => !ores.all[i].gone && (!at || at.d === ores.all[i]), MOST.sink - stance.sink) : null;
		if (asks && at) leave();
		else if (asks && free && dig.at) begin(ores.all[dig.at.i]);
		if (at && !at.leaving && (game.life.dead !== null || game.rides || Math.hypot(at.d.v.x - feet.x, at.d.v.z - feet.z) > LEAVES)) leave();
		if (at && !at.leaving) {
			const has = carried();
			if (has) pick.geometry = picks[has];
			else leave();
		}
		if (strikes && at) strike();
		if (open && at?.ready) {
			open = Math.max(0, open - dt);
			if (!open && at.d.work) {
				closed(at.d);
				pack.news.push(words('news.seam_closes'));
			}
		}
		if (at || stance.leans || stance.sink) {
			const k = 1 - Math.exp(-dt * SETTLES);
			const [leant, sunk] = [(stance.to.leans - stance.leans) * k, (stance.to.sink - stance.sink) * k];
			stance.leans += leant;
			stance.sink += sunk;
			if (anchor && Math.abs(leant) + Math.abs(sunk) > 1e-5) {
				const { me } = game;
				const way = anchor.clone().sub(camera.position).add(new Vector3(Math.sin(me.yaw) * leant, sunk, Math.cos(me.yaw) * leant));
				me.yaw = Math.atan2(-way.x, -way.z);
				me.pitch = Math.atan2(way.y, Math.hypot(way.x, way.z));
			}
			if (!at && Math.abs(stance.leans) + stance.sink < 0.005) stance.leans = stance.sink = 0;
			game.leans = stance.leans;
			game.sink = stance.sink;
			legs.stoops = stance.sink > 0.3;
		}
		if (at) {
			const going = at.course?.go(dt) ?? false;
			mine.out = going ? at.course!.out : 1;
			if (!going) at.course = null;
			if (!going && at.leaving) {
				if (hands.works === mine) hands.works = null;
				pick.visible = false;
				at = null;
			}
		}
		dig.out = at !== null;
		dig.says = says();
		const v = at?.d.v;
		const next = at?.d.work?.next;
		const shine = v ? glints(action('mining', v.ore), skills.level('mining')) : 0;
		glint.visible = !!(v && next && (shine > 0 || open > 0) && at!.ready);
		if (glint.visible && v && next) {
			const { out } = axes(v);
			at!.d.rock.on(next[0], next[1], 0.05, glint.position);
			glint.lookAt(glint.position.clone().add(out));
			const pulse = open > 0 ? ringing(OPEN - open) : shine * (0.6 + 0.4 * Math.sin(now * 5));
			glint.scale.setScalar(0.4 + 0.6 * pulse);
			bright.uniforms.uGlow.value = 2 * pulse;
		}
	};

	/** What E and the mouse would do now. */
	function says(): [string, string][] {
		const xp = skills.xp.mining ?? 0;
		const level = skills.level('mining');
		const much = Math.floor((100 * (xp - needs('mining', level))) / Math.max(1, needs('mining', level + 1) - needs('mining', level)));
		if (at) return at.leaving ? [] : [[words('keys.click'), words('prompts.strike_seam', { level, much })], ['E', words('prompts.stow_pick')]];
		if (!game.dig.at) return [];
		const a = action('mining', ores.all[game.dig.at.i].v.ore);
		if (level < a.required_level) return [['E', words('prompts.mine_low', { what: gloss(a.name), level: a.required_level })]];
		if (!carried()) return [['E', words('prompts.mine_no_pick', { what: gloss(a.name) })]];
		return [['E', gloss(a.name)]];
	}
}
