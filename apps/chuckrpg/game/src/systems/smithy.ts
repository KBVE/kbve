import { BoxGeometry, Color, Group, Mesh, Object3D, Quaternion, Vector3, type Scene } from 'three';
import type { Triple } from '../arms';
import { Course } from '../course';
import { HAMMER, INKED, hammer, inkAt, inks, part } from '../gear';
import { BED, LAID, coals } from '../forge';
import type { Game, System } from '../game';
import { crafts, gives, paged, spends, stows, teaches, turned, wants } from '../craft';
import { DRAWS, HIP, SHEATHES, wielding, type Aim } from '../moves';
import { nameFor, type Ref } from '../pack';
import { surface } from '../psx';
import type { HeldItem } from '../rows';
import { offers, salvaged } from '../salvage';
import { Shards } from '../shards';
import { needs, type Action } from '../skill';
import { Forging, PLACES, Smelting, packs, recipes, type Facility } from '../smithing';
import type { Entry } from '../tatters';
import { plain } from '../trinkets';
import { gloss, words } from '../words';
import { Thing } from './things';

/** How far off the edge of the forge or the anvil the player can go before the work is left, and how far from the metal they can hammer it, in metres, and the most they lean over the metal and stoop to it, and how far ahead of the eye and below it a blow lands best. */
const LEAVES = 2.4;
const REACH = 1.4;
const MOST = { leans: 0.75, sinks: 0.3 };
const SPARE = { ahead: 0.5, down: 0.32 };
const SETTLES = 8;
/** How long each part takes, in seconds. */
const TAKES = { ready: 0.3, raise: 0.22, blow: 0.09, stay: 0.07, back: 0.2, push: 0.2, fire: 1.4 };
/** The bar on the anvil: how long, and how high and wide a place is when done, and how much for each blow it still wants, in metres. */
export const BAR = { long: 0.36, high: 0.014, thick: 0.013, wide: 0.075, narrows: 0.008 };
/** How much shorter each piece of it is in the fire, how far the coals come up about it, and how far out from its middle it lies on them, in metres. */
const MELTS = { short: 0.55, sinks: 0.01, r: 0.13 };
/** How far to the side of the bar is still a blow at it, in metres. */
const ASIDE = 0.12;
const READY = wielding([0.2, -0.24, -0.38], [-0.1, 0.75, -0.65], [0, -0.6, -0.8]);
/** The hand on the bellows' pole, up and pushed down. */
const POLE = wielding([0.24, -0.12, -0.42], [-1, 0.05, 0], [0, 0, -1]);
const PUSHED = wielding([0.24, -0.4, -0.44], [-1, 0.05, 0], [0, 0, -1]);
/** What metal looks like from cold to burning. */
const COLOURS = [new Color(0x6a6660), new Color(0x8a2414), new Color(0xe8641c), new Color(0xfff0c0)];

const up = new Vector3(0, 1, 0);

/** How far along the metal a look comes down on it, by its place, or null off it. */
export function place(eye: Vector3, look: Vector3, middle: Vector3, along: Vector3): number | null {
	if (look.y >= -0.05) return null;
	const at = eye.clone().addScaledVector(look, (middle.y - eye.y) / look.y).sub(middle);
	const u = at.dot(along);
	if (Math.abs(u) > BAR.long / 2 + 0.04 || Math.abs(at.dot(along.clone().cross(up))) > ASIDE) return null;
	return Math.max(0, Math.min(PLACES - 1, Math.floor((u / BAR.long + 0.5) * PLACES)));
}

interface Job {
	at: Facility;
	a: Action;
	/** What is melted down, if that is what is done. */
	old?: HeldItem;
	/** The middle of the work, how far it is from there to the edge of what it is done on, and which way the metal lies. */
	middle: Vector3;
	edge: number;
	along: Vector3;
	/** Where the metal lies. */
	lies: Vector3;
	melt: Smelting | null;
	forge: Forging | null;
	course: Course | null;
	ready: boolean;
	leaving: boolean;
	drawn: boolean;
	/** Whether the metal is in the fire, and whether it is to go there once the hand is free. */
	away: boolean;
	heats: boolean;
}

/** The forge and the anvil: what can be made at each, and the making of it. */
export function smithy(game: Game, scene: Scene): System {
	const { feet, hands, pack, shield, skills, smith, stage } = game;
	const { camera } = stage;
	const { right } = hands;
	const sheet = inks();
	const hot = surface({ map: sheet, smooth: true });
	const bar = new Group();
	const pieces = Array.from({ length: PLACES }, () => new Mesh(part(new BoxGeometry(1, 1, 1), 'linen'), hot));
	const mark = new Mesh(part(new BoxGeometry(0.012, 0.012, 0.03), 'linen'), surface({ map: sheet, glow: 1.2, smooth: true }));
	bar.add(...pieces, mark);
	bar.visible = false;
	scene.add(bar);
	const sparks = new Shards(sheet, INKED);
	scene.add(sparks.mesh);
	const tool = new Mesh(hammer(), surface({ map: sheet, smooth: true, place: camera.matrixWorld }));
	tool.position.y = -HAMMER.held;
	tool.visible = false;
	tool.frustumCulled = false;
	tool.renderOrder = -2;
	right.grip.add(tool);
	game.later.push(tool, bar, sparks.mesh);

	let job: Job | null = null;
	const stance = { leans: 0, sinks: 0 };
	/** What is being chosen at, and where that is. */
	let asks: { at: Facility; middle: Vector3; edge: number; page: number } | null = null;
	/** Work that was left before it was done, which is gone on with as it was. */
	const left = new Map<string, Forging>();
	const work = { aim: (): Aim => job?.course?.aim ?? right.aim(job?.at === 'anvil' ? READY : POLE), out: 0 };
	const posed = (p: typeof READY) => () => right.aim(p);
	const look = new Vector3();

	const workOf = (e: number): { middle: Vector3; edge: number } => {
		const { box, parts } = Thing[e];
		const middle = box.getCenter(new Vector3()).setY(box.max.y - (kindOf(e) === 'forge' ? BED.down : 0)).applyMatrix4(parts[0].mesh.matrixWorld);
		return { middle, edge: Math.min(box.max.x - box.min.x, box.max.z - box.min.z) / 2 };
	};
	const kindOf = (e: number | null): Facility | null => {
		const name = e !== null && Thing[e] ? plain(Thing[e].parts[0].item.name) : '';
		return name === 'forge' || name === 'anvil' ? name : null;
	};

	const list = (all: { ref: string; count: number }[]) => all.map(({ ref, count }) => words('prompts.smith_part', { count, item: nameFor(ref) })).join(', ');

	/** What is on the list now: all there is, or as much as leaves a key to turn it over. */
	const shown = (): readonly Entry[] => paged(lines(), asks!.page);
	const lines = (): Entry[] => {
		const { at, edge, middle } = asks!;
		const level = skills.level('smithing');
		const made = recipes(at).map((a): Entry => {
			const what = nameFor(a.outputs![0].item_ref);
			return {
				says: level < a.required_level ? words('talk.smith.low', { what, level: a.required_level }) : words('talk.smith.takes', { what, list: list(a.inputs!.map((i) => ({ ref: i.item_ref, count: i.quantity }))) }),
				does: () => {
					if (level < a.required_level) return words('talk.smith.too_low', { level: a.required_level });
					const short = wants(a, (ref) => pack.count(ref));
					if (short.length) return words('talk.smith.short', { list: list(short) });
					if (packs(a)) return makes(a, false);
					begin(at, a, middle, edge, level);
				},
			};
		});
		return at === 'forge' ? [...made, ...offers(game, 'smithing', (a, item) => begin(at, a, middle, edge, level, item))] : made;
	};

	function offer(line?: string): void {
		if (!asks) return;
		const level = skills.level('smithing');
		const much = Math.floor((100 * ((skills.xp.smithing ?? 0) - needs('smithing', level))) / Math.max(1, needs('smithing', level + 1) - needs('smithing', level)));
		smith.talk = {
			name: words(asks.at === 'forge' ? 'talk.smith.forge' : 'talk.smith.anvil', { level, much }),
			line: line ?? words(asks.at === 'forge' ? 'talk.smith.smelt' : 'talk.smith.hammer'),
			choices: [
				...shown().map(({ says }, k): [string, string] => [String(k + 1), says]),
				...(lines().length > shown().length ? [['9', words('talk.smith.more')] as [string, string]] : []),
				['E', words('talk.leave')],
			],
		};
	}

	function choose(n: number): void {
		const one = shown()[n];
		if (!one) {
			if (n !== 8 || lines().length <= 9) return;
			asks!.page = turned(lines(), asks!.page);
			return offer();
		}
		const no = one.does();
		if (no) return offer(no);
		asks = smith.talk = null;
	}

	function begin(at: Facility, a: Action, middle: Vector3, edge: number, level: number, old?: HeldItem): void {
		game.blocking = false;
		const drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		const forge = at === 'anvil' ? (left.get(a.ref) ?? new Forging(a, level)) : null;
		const lies = middle.clone();
		if (at === 'forge') {
			const to = new Vector3(feet.x - middle.x, 0, feet.z - middle.z).setLength(LAID);
			lies.add(to).y += coals(to.x, to.z, MELTS.r) - MELTS.sinks;
		}
		job = {
			at, a, middle, edge, lies, forge, drawn, old, heats: false,
			along: new Vector3(Math.cos(game.me.yaw), 0, -Math.sin(game.me.yaw)),
			melt: at === 'forge' ? new Smelting(a, level) : null,
			ready: false, leaving: false, away: at === 'anvil',
			course: null,
		};
		job.course = new Course([
			...(drawn ? [{ long: SHEATHES, to: () => right.aim(HIP), does: () => (tool.visible = at === 'anvil', void (shield.sheathed = true)) }] : []),
			{ long: TAKES.ready, to: posed(at === 'anvil' ? READY : POLE), does: () => (at === 'anvil' ? fire() : job && (job.ready = true)) },
		]);
		tool.visible = at === 'anvil' && !drawn;
		hands.works = work;
	}

	/** Puts the metal in the fire and takes it out again hot. */
	function fire(): void {
		if (!job?.forge) return;
		[job.away, job.ready, job.heats] = [true, false, false];
		job.course = new Course([
			{ long: 0, to: posed(READY) },
			{
				long: TAKES.fire,
				to: posed(READY),
				does: () => {
					if (!job?.forge || job.leaving) return;
					job.forge.reheat();
					[job.away, job.ready] = [false, true];
				},
			},
		]);
	}

	function leave(): void {
		if (!job || job.leaving) return;
		const { a, drawn, forge } = job;
		if (forge && !forge.finished && !forge.broken) left.set(a.ref, forge);
		else left.delete(a.ref);
		[job.leaving, job.ready] = [true, false];
		const was = work.aim();
		job.course = new Course([
			{ long: 0, to: () => was },
			...(drawn && pack.sword ? [{ long: TAKES.back, to: () => right.aim(HIP), does: () => (shield.sheathed = tool.visible = false) }, { long: DRAWS }] : [{ long: TAKES.back }]),
		]);
	}

	function makes(a: Action, spotless: boolean): void {
		if (!spends(pack, a)) return void pack.news.push(words('news.smith_short'));
		const level = skills.level('smithing');
		const rose = crafts(a, () => {
			stows(pack, gives(a, level, Math.random));
			if (spotless) pack.news.push(words('news.smith_spotless'));
			return skills.gain('smithing', teaches(a, level, spotless));
		});
		if (rose !== null) pack.news.push(words('news.smithing_rose', { level: rose }));
	}

	function push(): void {
		if (!job?.ready || !job.melt) return;
		job.ready = false;
		const { melt } = job;
		job.course = new Course([
			{ long: 0, to: posed(POLE) },
			{ long: TAKES.push, to: posed(PUSHED), does: () => (melt.push(), void game.forge.blown++) },
			{ long: TAKES.push, to: posed(POLE), does: () => job && !job.leaving && (job.ready = true) },
		]);
	}

	/** The middle of the hammer's face, by which a blow is aimed. */
	const face = new Object3D();
	face.position.y = HAMMER.head;
	tool.add(face);
	const bones: Object3D[] = [];
	game.own.traverse((o) => bones.push(o));
	const kept = bones.map(() => new Quaternion());
	const got = new Vector3();

	/** The hand that has the hammer's head at a place in the world, its haft coming down on it as it lands and leaning back while it is `high` over that. */
	function blow(to: Vector3, high: number): Aim {
		const { reach, shoulder } = right;
		const head = camera.worldToLocal(to.clone());
		const into = camera.worldToLocal(to.clone().sub(up)).sub(head).normalize();
		const haft = head.clone().sub(shoulder);
		haft.addScaledVector(into, -haft.dot(into)).normalize().addScaledVector(into, high > 0.1 ? -0.6 : 0.45).normalize();
		const fist = head.clone().addScaledVector(haft, HAMMER.held - HAMMER.head);
		const pose = () => right.aim(wielding(fist.toArray() as Triple, haft.toArray() as Triple, into.toArray() as Triple));
		// Posing the arm to find the blow leaves it so, and this frame is drawn as it stands.
		bones.forEach((b, k) => kept[k].copy(b.quaternion));
		for (let k = 0; k < 6; k++) {
			const { at, turn, curl } = pose();
			right.apply(at, turn, curl);
			face.updateWorldMatrix(true, false);
			fist.add(head).sub(face.getWorldPosition(got)).sub(shoulder).clampLength(0, reach * 0.95).add(shoulder);
		}
		bones.forEach((b, k) => b.quaternion.copy(kept[k]));
		return pose();
	}

	function strike(): void {
		if (!job?.ready || !job.forge) return;
		const at = place(camera.position, look, job.middle, job.along);
		if (at === null) return;
		if (Math.hypot(job.middle.x - feet.x, job.middle.z - feet.z) > REACH) return void pack.news.push(words('news.smith_far'));
		const { hot } = job.forge;
		job.ready = false;
		const there = spot(job, at);
		const swung = (high: number) => () => blow(there.clone().setY(there.y + high), high);
		job.course = new Course([
			{ long: 0, to: posed(READY) },
			{ long: TAKES.raise, to: swung(0.3) },
			{ long: TAKES.blow, to: swung(0), does: () => landed(at, there, hot) },
			{ long: TAKES.stay, to: swung(0.02) },
			{ long: TAKES.back, to: posed(READY), does: () => job && !job.leaving && (job.ready = true) },
		]);
	}

	function landed(at: number, there: Vector3, hot: boolean): void {
		const { a, forge } = job!;
		if (!forge) return;
		const beat = forge.strike(at, hot);
		sparks.floor = feet.y;
		sparks.burst(there, up, beat === 'draws' ? 10 : beat === 'cold' ? 2 : 5, inkAt(beat === 'draws' ? 'gold' : 'steel'), 0.3);
		game.me.pitch -= 0.006;
		if (beat !== 'draws') pack.news.push(words(forge.broken ? 'news.smith_breaks' : beat === 'cold' ? 'news.smith_cold' : beat === 'folds' ? 'news.smith_folds' : 'news.smith_thin'));
		if (forge.broken) spends(pack, a);
		if (forge.finished) makes(a, forge.spotless);
		if (forge.finished || forge.broken) leave();
	}

	/** Where a place along the metal is. */
	const spot = ({ middle, along }: Job, at: number): Vector3 => middle.clone().addScaledVector(along, ((at + 0.5) / PLACES - 0.5) * BAR.long);

	function show(): void {
		bar.visible = job !== null && !job.leaving && !job.away;
		mark.visible = false;
		if (!job || !bar.visible) return;
		const { along, band, forge, heat, lies, melt, middle } = { ...job, ...(job.forge ?? job.melt)! };
		bar.position.copy(lies);
		bar.rotation.y = Math.atan2(-along.z, along.x);
		pieces.forEach((p, k) => {
			const thick = forge ? forge.thick[k] : 2;
			const high = BAR.high + BAR.thick * thick;
			// Ore in the fire draws together as it melts.
			const long = (BAR.long / PLACES) * (melt ? MELTS.short : 0.97);
			p.scale.set(long, high, BAR.wide - BAR.narrows * thick);
			p.position.set((k - (PLACES - 1) / 2) * long * (melt ? 1 : 1 / 0.97), high / 2, 0);
		});
		const t = Math.max(0, heat < band.low ? (heat / band.low) * 1.4 : heat <= band.high ? 2 : 2 + (heat - band.high) / Math.max(0.01, 1 - band.high));
		const k = Math.min(2, Math.floor(t));
		(hot.uniforms.uTint.value as Color).copy(COLOURS[k]).lerp(COLOURS[k + 1], t - k);
		hot.uniforms.uGlow.value = heat < band.low ? heat * 0.8 : 1.2;
		const on = forge && job.ready ? place(camera.position, look, middle, along) : null;
		if (on === null) return;
		mark.visible = true;
		mark.position.set(((on + 0.5) / PLACES - 0.5) * BAR.long, BAR.high, BAR.wide / 2 + 0.03);
	}

	return (dt) => {
		const { answers, asks: pressed, heats, strikes } = smith;
		[smith.asks, smith.answers, smith.heats, smith.strikes] = [false, null, false, false];
		sparks.update(dt, camera.position);
		camera.getWorldDirection(look);
		const calm = game.awake && !game.menu && game.life.dead === null && !game.rides && !game.carries;
		const kind = kindOf(game.thing);
		const free = calm && !hands.touch && !hands.holding && !hands.gathers && !hands.works && !hands.move && !game.swapping;
		const gone = ({ edge, middle }: { edge: number; middle: Vector3 }) => Math.hypot(middle.x - feet.x, middle.z - feet.z) - edge > LEAVES;
		smith.at = !job && calm && kind !== null;
		if (asks) {
			if (pressed || !free || gone(asks)) asks = smith.talk = null;
			else if (answers) choose(answers - 1);
		} else if (pressed && smith.at && free) {
			asks = { at: kind!, ...workOf(game.thing!), page: 0 };
			offer();
		}
		if (job && !job.leaving) {
			if ((pressed && !asks) || game.life.dead !== null || game.rides || gone(job)) leave();
			else if ((job.heats ||= heats && !job.away && !!job.forge) && job.ready) fire();
			else if (strikes) job.at === 'anvil' ? strike() : push();
		}
		if (job && !job.leaving) {
			if (!job.away) job.forge?.cool(dt);
			const { a, melt, old } = job;
			if (melt && (job.ready || job.course)) {
				melt.step(dt);
				if (melt.slag) {
					if (old) salvaged(game, 'smithing', a, old, { spoiled: true, spotless: false });
					else spends(pack, a);
					pack.news.push(words('news.smith_slag'));
					leave();
				} else if (melt.finished) {
					if (old) salvaged(game, 'smithing', a, old, { spoiled: false, spotless: melt.spotless });
					else makes(a, melt.spotless);
					leave();
				}
			}
		}
		if (job || stance.leans || stance.sinks) {
			const over = job && !job.leaving && job.at === 'anvil' ? job.middle : null;
			const k = 1 - Math.exp(-dt * SETTLES);
			const settle = (is: number, to: number) => (!job && is < 0.005 ? 0 : is + (to - is) * k);
			stance.leans = settle(stance.leans, over ? Math.max(0, Math.min(MOST.leans, Math.hypot(over.x - feet.x, over.z - feet.z) - SPARE.ahead)) : 0);
			stance.sinks = settle(stance.sinks, over ? Math.max(0, Math.min(MOST.sinks, camera.position.y + stance.sinks - over.y - SPARE.down)) : 0);
			[game.leans, game.sink] = [stance.leans, stance.sinks];
		}
		if (job) {
			const { course } = job;
			const going = course?.go(dt) ?? false;
			work.out = going ? course!.out : 1;
			// A step may have set the hand on another course.
			if (!going && job.course === course) {
				job.course = null;
				if (job.leaving) {
					if (hands.works === work) hands.works = null;
					tool.visible = false;
					job = null;
				}
			}
		}
		show();
		smith.out = job !== null;
		game.forge.heat = job?.at === 'forge' ? (job.melt?.heat ?? 0) : 0;
		const now = job && !job.leaving ? (job.forge ?? job.melt) : null;
		smith.work = now && { heat: job!.away ? 0 : now.heat, band: now.band, done: now.done, flaws: now instanceof Forging ? now.flaws : Math.ceil(now.burnt * 3) };
		smith.says = says();
	};

	function says(): [string, string][] {
		if (job) {
			if (job.leaving) return [];
			const stops: [string, string] = ['E', words('prompts.smith_leave')];
			if (job.melt) return [[words('keys.click'), words('prompts.smith_bellows', { what: job.old ? nameFor(job.old.item_ref) : gloss(job.a.name) })], stops];
			return [[words('keys.click'), words('prompts.smith_strike', { what: gloss(job.a.name) })], ['R', words('prompts.smith_heat')], stops];
		}
		return smith.at ? [['E', words(kindOf(game.thing) === 'forge' ? 'prompts.smith_forge' : 'prompts.smith_anvil')]] : [];
	}
}
