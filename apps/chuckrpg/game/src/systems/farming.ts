import { Matrix4, Mesh, Object3D, Quaternion, Vector3, type BufferGeometry, type Scene } from 'three';
import type { Triple } from '../arms';
import { along, asked, calm, ease, free, pays, stows, trade } from '../craft';
import { CAN, HOE, LENGTH, LENGTHS, can, damp, furrow, hoe, plant, plot } from '../crops';
import { BEDS, CROPS, DAMP, EACH, Furrow, GARDEN, HOLES, Pull, Sowing, bedAt, brings, draws, fallow, farm, grow, grows, hole, kept, middle, pour, phase, state, straight, type Bed, type Crop } from '../farming';
import type { Game, System } from '../game';
import { wielding, type Aim } from '../moves';
import { nameFor, type Ref } from '../pack';
import { professiondb } from '../rows';
import { casts } from '../shadow';
import { Shards } from '../shards';
import { surface } from '../psx';
import { Busy, Reacher, Stance } from '../stance';
import { ground } from '../valley';
import { DYED, Sprout, dyeAt, dyes, merged, verdure } from '../wild';
import { gloss, words } from '../words';

/** How near a bed has to be to be worked, how far off its middle the player can go before the work is left, and how far off the plot is drawn, in metres. */
const REACH = 2.1;
const LEAVES = 2.7;
const SEEN = 60;
/** Where each kind of work is brought to before the eye, and the most the player leans and gets down for it, in metres. */
const STANCES = {
	till: { spare: { ahead: 0.95, down: 1.05 }, most: { leans: 0.35, sinks: 0.4 } },
	sow: { spare: { ahead: 0.62, down: 0.5 }, most: { leans: 0.5, sinks: 0.85 } },
	water: { spare: { ahead: 0.85, down: 0.85 }, most: { leans: 0.35, sinks: 0.5 } },
	reap: { spare: { ahead: 0.55, down: 0.42 }, most: { leans: 0.55, sinks: 0.95 } },
};
type Work = keyof typeof STANCES;
/** How near a look has to come to a plant to be at it, in metres. */
const ROUND = 0.17;
/** How wet every plant is to be for a bed to be done. */
const WELL = 0.6;
/** How long before the seed hand sets out, and a pulled plant takes to the hand, in seconds. */
const WAITS = 0.5;
const FLIES = 0.45;
const FOLLOWS = 14;
/** Where the can stands when nobody has it. */
const STANDS = { x: GARDEN.x + 2.47, z: GARDEN.z + 0.9 };

interface Job {
	bed: number;
	work: Work;
	flaws: number;
	/** The furrow the hoe is in, and which; the seed hand; and the plant being pulled up, and which. */
	line: { k: 0 | 1; from: 0 | 1; f: Furrow } | null;
	sowing: Sowing | null;
	crop: Crop | null;
	pull: { k: number; p: Pull } | null;
	waits: number;
}

const v3 = (x: number, y: number, z: number) => new Vector3(x, y, z);
const UP = v3(0, 1, 0);

/** The hamlet's plot: tilled with a hoe, sown, watered and reaped, a bed at a time. `tick` has it grow wherever else the player is. */
export function farming(game: Game, scene: Scene): { run: System; tick: (dt: number) => void; beds: Bed[] } {
	const { feet, hands, me, pack, skills, stage } = game;
	const { camera } = stage;
	const { right } = hands;
	const t = trade();
	game.trades.push(t);
	const beds = kept(game.resumes?.outside?.farm);
	game.keeps.push((save) => void (save.outside!.farm = beds.map((b) => ({ ...b, furrows: [...b.furrows], ends: [...b.ends], holes: [...b.holes], wet: b.wet.map((w) => Math.round(w * 1000) / 1000) }))));

	const stuff = verdure();
	const level = (x: number, z: number) => ground({ x, z });
	const plots = beds.map((_, n) => {
		const m = middle(n);
		const lines = [-1, 1].map((s) => {
			const mesh = new Mesh(furrow(m.x + s * GARDEN.aside, m.z, level), stuff);
			mesh.visible = false;
			scene.add(mesh);
			return mesh;
		});
		const crops = casts(new Mesh(undefined, stuff));
		crops.visible = false;
		scene.add(crops);
		return { lines, crops, drawn: '', wet: '' };
	});
	const lying = new Mesh(plot(level), stuff);
	const stands = casts(new Mesh(can(), stuff));
	stands.position.set(STANDS.x, level(STANDS.x, STANDS.z), STANDS.z);
	stands.rotation.y = 2.4;
	scene.add(lying, stands);

	/** The line a furrow is to follow, between two pegs. */
	const peg = (z: number) => new Sprout().stem([v3(0, -0.05, z), v3(0, 0.13, z)], 0.011, 0.009, 'wood', 5);
	const cord = new Mesh(merged([peg(-GARDEN.long / 2 - 0.13).build(), peg(GARDEN.long / 2 + 0.13).build(), new Sprout().stem([v3(0, 0.115, -GARDEN.long / 2 - 0.13), v3(0, 0.1, 0), v3(0, 0.115, GARDEN.long / 2 + 0.13)], 0.0035, 0.0035, 'cream', 4).build()]), stuff);
	/** The hollows seeds go in. */
	const hollow = new Sprout().turned(v3(0, 0, 0), [[0.075, 0.004], [0.052, 0.026], [0.03, 0.008], [0, 0.002]], 'soil', 8, 0.1, 0.9).build();
	const hollows = Array.from({ length: HOLES }, () => new Mesh(hollow, stuff));
	const loose = new Mesh(hollow, stuff);
	loose.matrixAutoUpdate = false;
	scene.add(cord, loose, ...hollows);
	const bits = new Shards(dyes(), DYED);
	scene.add(bits.mesh);

	const held = surface({ map: dyes(), smooth: true, place: camera.matrixWorld });
	const tools = { till: new Mesh(hoe(), held), water: new Mesh(can(), held) };
	// The blade looks back at whoever draws it, and the can hangs from the fist by its handle.
	tools.till.rotation.y = Math.PI;
	tools.till.position.y = -HOE.held;
	tools.water.rotation.x = Math.PI / 2;
	tools.water.position.set(0, 0.01, -CAN.handle);
	const ends = { till: new Object3D(), water: new Object3D() };
	ends.till.position.set(0, -0.05, -0.12);
	ends.water.position.set(0, CAN.spout + 0.02, -CAN.out - 0.045);
	for (const w of ['till', 'water'] as const) {
		tools[w].visible = tools[w].frustumCulled = false;
		tools[w].renderOrder = -2;
		tools[w].add(ends[w]);
		right.grip.add(tools[w]);
	}
	game.later.push(tools.till, tools.water, cord, loose, bits.mesh, ...hollows);
	const shapes = new Map<string, BufferGeometry>();
	const shape = (crop: Crop, at: number) => {
		const key = `${crop}${at}`;
		return shapes.get(key) ?? shapes.set(key, plant(crop, at)).get(key)!;
	};

	let job: Job | null = null;
	/** The bed whose crop is being chosen. */
	let asks: number | null = null;
	const stance = new Stance(game);
	const reacher = new Reacher(right, game.own);
	/** Where the end of what is held is to be, in the world, and whether it is at its work there. */
	const target = new Vector3();
	const goal = new Vector3();
	let works = 0;
	const local = new Vector3();
	const hand = { at: v3(0.18, -0.22, -0.4), curl: 0.6 };
	const rest = (): Aim => {
		const w = job?.work ?? last;
		if (w === 'till') {
			camera.worldToLocal(local.copy(target));
			const haft = local.clone().sub(right.shoulder).negate().normalize().add(v3(-0.02, 0.42, 0.12)).normalize();
			const into = local.clone().sub(right.shoulder).normalize();
			const fist = local.clone().addScaledVector(haft, HOE.held);
			return reacher.fit(ends.till, local, fist, (f) => right.aim(wielding(f.toArray() as Triple, haft.toArray() as Triple, into.toArray() as Triple)));
		}
		if (w === 'water') {
			camera.worldToLocal(local.copy(target));
			const tips = 0.62 * works;
			const [ahead, down] = [v3(0.05 - 0.2 * works, -Math.sin(tips), -Math.cos(tips)), v3(0, -Math.cos(tips), Math.sin(tips))];
			const fist = local.clone().add(v3(0.08, 0.05, 0.38));
			return reacher.fit(ends.water, local, fist, (f) => right.aim(wielding(f.toArray() as Triple, ahead.toArray() as Triple, down.toArray() as Triple)));
		}
		return right.aim({ at: hand.at.toArray() as Triple, point: w === 'sow' ? [-0.25, -0.62, -0.74] : [-0.3, -0.5, -0.8], palm: w === 'sow' ? [-0.2, -0.7, 0.6] : [-0.8, -0.35, 0.3], curl: hand.curl });
	};
	let last: Work = 'till';
	const busy = new Busy(game, rest, (it) => {
		for (const w of ['till', 'water'] as const) tools[w].visible = it && last === w;
		stands.visible = !(it && last === 'water');
	});

	const look = new Vector3();
	const on = new Vector3();
	const spot = new Vector3();
	const m4 = new Matrix4();
	const turn = new Quaternion();
	const size = new Vector3();
	/** How far up they looked at the end of the last frame. */
	let pitch = 0;
	let flies = 0;
	const from = new Vector3();

	/** Where a look comes down on the plot's ground, if it does. */
	function lands(): Vector3 | null {
		if (look.y > -0.08) return null;
		const y = stands.position.y;
		return on.copy(look).multiplyScalar((y - camera.position.y) / look.y).add(camera.position);
	}
	/** Which plant of a bed a look is at. */
	function at(bed: number, high: number): number | null {
		let [best, least]: [number | null, number] = [null, ROUND];
		for (let k = 0; k < HOLES; k++) {
			const h = hole(bed, k);
			spot.set(h.x, level(h.x, h.z) + high, h.z).sub(camera.position);
			const off = Math.sqrt(Math.max(0, spot.lengthSq() - spot.dot(look) ** 2));
			if (off < least) [best, least] = [k, off];
		}
		return best;
	}

	const lies = (bed: number, k: number, up = 0, scale = 1): Matrix4 => {
		const h = hole(bed, k);
		const s = scale * (0.9 + ((k * 7 + bed * 3) % 5) * 0.05);
		return m4.compose(spot.set(h.x, level(h.x, h.z) + 0.03 + up, h.z), turn.setFromAxisAngle(UP, k * 2.1 + bed), size.set(s, s, s));
	};
	/** How large a plant is within its stage, in tenths. */
	const tall = (b: Bed): number => {
		const parts = grows(b.crop!).stages.length - 1;
		const within = b.grown >= 1 ? 1 : (b.grown * parts) % 1;
		return Math.round((phase(b) ? 0.72 + 0.28 * within : 0.3 + 0.9 * within) * 10) / 10;
	};

	/** Has a bed look as it is. */
	function show(n: number): void {
		const b = beds[n];
		const p = plots[n];
		const wet = b.wet.map((w) => Math.round(w * 12)).join() + b.fed;
		if (wet !== p.wet) {
			p.wet = wet;
			p.lines.forEach((mesh, k) => damp(mesh.geometry, b.wet.slice(k * EACH, (k + 1) * EACH), b.fed));
		}
		p.lines.forEach((mesh, k) => {
			const many = Math.round(b.furrows[k] * LENGTHS);
			mesh.visible = many > 0;
			mesh.geometry.setDrawRange((b.ends[k] ? LENGTHS - many : 0) * LENGTH, many * LENGTH);
		});
		const pulled = job?.bed === n ? job.pull?.k : undefined;
		const drawn = b.crop ? `${b.crop}${phase(b)},${tall(b)},${b.holes.join('')},${pulled}` : '';
		if (drawn === p.drawn) return;
		p.drawn = drawn;
		p.crops.geometry.dispose();
		const all = b.crop ? b.holes.flatMap((h, k) => (h === 1 && k !== pulled ? [shape(b.crop!, phase(b)).clone().applyMatrix4(lies(n, k, 0, tall(b)))] : [])) : [];
		p.crops.visible = all.length > 0;
		if (all.length) p.crops.geometry = merged(all);
	}

	const knows = () => skills.level('farming');

	function begin(bed: number, work: Work, crop: Crop | null = null): void {
		if (!pack.tool('hoe') && (work === 'till' || work === 'sow')) return void pack.news.push(words('news.farm_no_hoe'));
		job = { bed, work, crop, flaws: 0, line: null, sowing: work === 'sow' ? new Sowing(knows()) : null, pull: null, waits: WAITS };
		last = work;
		const m = middle(bed);
		const y = level(m.x, m.z);
		const { most, spare } = STANCES[work];
		stance.over(v3(m.x, y, m.z), spare, most);
		// What is held comes up from beside the player, not from where it last was.
		camera.getWorldDirection(look);
		target.copy(look).multiplyScalar(0.8).add(camera.position).setY(y + 0.25);
		works = 0;
		busy.begin();
	}

	function leave(): void {
		if (!job) return;
		if (job.sowing && !job.sowing.finished) sown(job);
		job = null;
		stance.up();
		busy.leave();
	}

	/** Wears the hoe as its work does, and more for work ill done. */
	function dent(flaws: number, care: number): void {
		const tool = pack.tool('hoe');
		if (tool) pack.dent(tool, Math.max(1, Math.round((1 + flaws) * Math.max(0.25, 1 - care * knows()))));
	}

	/** What the seed hand let go of is what grows there. */
	function sown({ bed, crop, flaws, sowing }: Job): void {
		const b = beds[bed];
		// The seed goes with the sowing, so that no save has the one without the other.
		if (!sowing!.sown.some(Boolean) || !pack.take(grows(crop!).seed_ref)) return void pack.news.push(words('news.farm_none_sown'));
		Object.assign(b, { crop, grown: 0, holes: [...sowing!.sown] });
		dent(flaws, farm('sow-crop').care_per_level ?? 0);
		pays(game, 'farming', farm('sow-crop'), !flaws);
		pack.news.push(words(flaws ? 'news.farm_sown' : 'news.farm_sown_well'));
	}

	function offer(bed: number, line?: string): void {
		asks = bed;
		const now = knows();
		t.talk = {
			name: `${gloss(professiondb.farming.name)} (${now}, ${along(skills, 'farming', now)}%)`,
			line: line ?? words('talk.farm.sow'),
			choices: [
				...CROPS.map((c, k): [string, string] => [String(k + 1), words('talk.farm.seed', { crop: nameFor(c), seed: nameFor(grows(c).seed_ref as Ref), count: pack.count(grows(c).seed_ref as Ref), days: grows(c).grow_days })]),
				...(beds[bed].fed ? [] : [[String(CROPS.length + 1), words('talk.farm.feed', { item: nameFor('compost'), count: pack.count('compost') })] as [string, string]]),
				['E', words('talk.leave')],
			],
		};
	}

	function choose(n: number): void {
		const bed = asks!;
		const crop = CROPS[n];
		if (!crop) {
			if (n !== CROPS.length || beds[bed].fed) return;
			if (!pack.count('compost')) return offer(bed, words('talk.farm.no_compost'));
			pack.take('compost');
			beds[bed].fed = true;
			return offer(bed, words('talk.farm.fed'));
		}
		const seed = grows(crop).seed_ref as Ref;
		if (!pack.count(seed)) return offer(bed, words('talk.farm.no_seed', { seed: nameFor(seed) }));
		if (!pack.tool('hoe')) return offer(bed, words('news.farm_no_hoe'));
		asks = t.talk = null;
		begin(bed, 'sow', crop);
	}

	/** Both ends of a furrow are open to begin at; one that is begun goes on from where it is. */
	function till(j: Job, dt: number, strikes: boolean, down: boolean): void {
		const b = beds[j.bed];
		const m = middle(j.bed);
		const p = lands();
		if (!p) return;
		const near = ([0, 1] as const).filter((k) => b.furrows[k] < 1).sort((a, c) => Math.abs(p.x - m.x - (a ? 1 : -1) * GARDEN.aside) - Math.abs(p.x - m.x - (c ? 1 : -1) * GARDEN.aside))[0];
		if (near === undefined) return;
		const k = j.line?.k ?? near;
		const x = m.x + (k ? 1 : -1) * GARDEN.aside;
		const along = Math.max(-0.05, Math.min(1.05, (p.z - m.z) / GARDEN.long + 0.5));
		cord.visible = busy.ready;
		cord.position.set(x, level(x, m.z), m.z);
		goal.set(Math.max(x - 0.3, Math.min(x + 0.3, p.x)), 0, m.z + (along - 0.5) * GARDEN.long);
		if (strikes && busy.ready && !j.line) {
			const from: 0 | 1 = b.furrows[k] ? b.ends[k] : along > 0.5 ? 1 : 0;
			const f = new Furrow(b.furrows[k], straight(knows()));
			if (f.takes(from ? 1 - along : along, p.x - x)) {
				b.ends[k] = from;
				j.line = { k, from, f };
			} else pack.news.push(words(b.furrows[k] ? 'news.farm_go_on' : 'news.farm_from_end'));
		}
		if (j.line && !down) j.line = null;
		if (j.line) {
			const { f, from } = j.line;
			const end = f.step(dt, from ? 1 - along : along, p.x - x);
			b.furrows[k] = f.done;
			if (end === 'crooked' || end === 'skips') {
				j.flaws++;
				pack.news.push(words(end === 'crooked' ? 'news.farm_crooked' : 'news.farm_skips'));
			}
			if (end !== 'rests' && Math.random() < dt * 26) {
				bits.floor = stands.position.y;
				bits.burst(spot.set(goal.x, stands.position.y + 0.05, goal.z), UP, 2, dyeAt('soil'), 0.3);
			}
			if (f.done >= 1) j.line = null;
		}
		goal.y = level(goal.x, goal.z) + (j.line ? -0.015 : 0.14);
		if (b.furrows.every((f) => f >= 1)) {
			Object.assign(b, { ...fallow(), furrows: [1, 1], ends: b.ends });
			dent(j.flaws, farm('till-earth').care_per_level ?? 0);
			pays(game, 'farming', farm('till-earth'), !j.flaws);
			pack.news.push(words(j.flaws ? 'news.farm_tilled' : 'news.farm_tilled_well'));
			leave();
		}
	}

	function sow(j: Job, dt: number, strikes: boolean): void {
		const s = j.sowing!;
		if (!busy.ready || !stance.there) return;
		j.waits -= dt;
		if (j.waits > 0) return;
		if (strikes) {
			const { k, sown: well } = s.drop();
			const h = hole(j.bed, k);
			hand.curl = 0.1;
			bits.floor = level(h.x, h.z);
			bits.burst(camera.localToWorld(spot.copy(hand.at)), v3(0, -1, 0), well ? 4 : 7, dyeAt('straw'), 0.1);
			if (!well) pack.news.push(words('news.farm_beside'));
		}
		if (s.step(dt) !== null) pack.news.push(words('news.farm_missed'));
		if (!s.finished) return;
		sown(j);
		leave();
	}

	function water(j: Job, dt: number, down: boolean): void {
		const b = beds[j.bed];
		const k = at(j.bed, 0.03) ?? null;
		const h = k === null ? lands() : hole(j.bed, k);
		const m = middle(j.bed);
		if (h) goal.set(Math.max(m.x - 0.7, Math.min(m.x + 0.7, h.x)), 0, Math.max(m.z - 0.8, Math.min(m.z + 0.8, h.z)));
		goal.y = level(goal.x, goal.z) + 0.34;
		const pours = down && busy.ready;
		works += ((pours ? 1 : 0) - works) * (1 - Math.exp(-dt * 9));
		if (!pours || works < 0.7) return;
		if (Math.random() < dt * 40) {
			bits.floor = stands.position.y;
			ends.water.getWorldPosition(spot);
			camera.localToWorld(spot);
			bits.burst(spot, v3(0, -1, 0), 2, dyeAt('water'), 0.09);
		}
		if (k === null || Math.hypot(target.x - goal.x, target.z - goal.z) > 0.16) return;
		if (pour(b, k, dt) === 'drowns') {
			j.flaws++;
			pack.news.push(words('news.farm_drowns'));
		}
		if (b.wet.every((w) => w >= WELL)) {
			pack.news.push(words(b.wet.some((w) => w > DAMP.high) ? 'news.farm_sodden' : 'news.farm_watered'));
			leave();
		}
	}

	function reap(j: Job, dt: number, strikes: boolean, down: boolean): void {
		const b = beds[j.bed];
		if (!j.pull) {
			const k = at(j.bed, 0.07);
			if (k === null || b.holes[k] !== 1) return;
			if (strikes && busy.ready) j.pull = { k, p: new Pull(draws(knows())) };
			return;
		}
		const { k, p } = j.pull;
		if (!down) return void (j.pull = null);
		const end = p.step(dt, me.pitch - pitch);
		if (!end) return;
		b.holes[k] = end === 'comes' ? 2 : 3;
		j.pull = null;
		flies = FLIES;
		loose.geometry = shape(b.crop!, phase(b));
		const h = hole(j.bed, k);
		from.set(h.x, level(h.x, h.z) + 0.18, h.z);
		bits.floor = from.y - 0.18;
		bits.burst(from, UP, end === 'comes' ? 7 : 12, dyeAt(end === 'comes' ? 'soil' : 'leaf'), 0.2);
		if (end === 'snaps') {
			j.flaws++;
			pack.news.push(words('news.farm_snaps'));
		}
		if (b.holes.includes(1)) return;
		const got = brings(b);
		stows(pack, [got]);
		pays(game, 'farming', farm('reap-crop'), !b.holes.includes(3));
		pack.news.push(words('news.farm_reaped', { count: got.count, item: nameFor(got.ref) }));
		beds[j.bed] = fallow();
		leave();
	}

	function run(dt: number): void {
		const { answers, asks: pressed, holds: down, strikes } = asked(t);
		for (const b of beds) grow(b, dt);
		bits.update(dt, camera.position);
		const seen = Math.hypot(GARDEN.x - feet.x, GARDEN.z - feet.z) < SEEN;
		camera.getWorldDirection(look);
		cord.visible = false;
		const idle = !job && !busy.on && free(game);
		const p = idle && seen ? lands() : null;
		const bed = p && Math.hypot(p.x - feet.x, p.z - feet.z) < REACH ? bedAt(p.x, p.z) : null;
		t.at = bed !== null;
		if (asks !== null) {
			const m = middle(asks);
			if (pressed || !free(game) || Math.hypot(m.x - feet.x, m.z - feet.z) > LEAVES) asks = t.talk = null;
			else if (answers) choose(answers - 1);
		} else if (pressed && idle && bed !== null) {
			const is = state(beds[bed]);
			if (is === 'tilled') offer(bed);
			else begin(bed, is === 'fallow' ? 'till' : is === 'ripe' ? 'reap' : 'water');
		}
		if (job) {
			const m = middle(job.bed);
			if ((pressed && busy.ready) || !calm(game) || Math.hypot(m.x - feet.x, m.z - feet.z) > LEAVES) leave();
			else if (job.work === 'till') till(job, dt, strikes, down);
			else if (job.work === 'sow') sow(job, dt, strikes);
			else if (job.work === 'water') water(job, dt, down);
			else reap(job, dt, strikes, down);
		}
		const k = 1 - Math.exp(-dt * FOLLOWS);
		if (job) target.lerp(goal, job.work === 'water' ? k * 0.6 : k);
		if (busy.on && (last === 'sow' || last === 'reap')) reach(k);
		if (seen) for (let n = 0; n < BEDS; n++) show(n);
		hollows.forEach((mesh, i) => {
			mesh.visible = job?.work === 'sow' && !job.sowing!.sown[i];
			if (mesh.visible) mesh.position.set(hole(job!.bed, i).x, level(hole(job!.bed, i).x, hole(job!.bed, i).z) + 0.035, hole(job!.bed, i).z);
		});
		drift(dt);
		stance.go(dt);
		if (busy.on) busy.go(dt);
		pitch = me.pitch;
		t.out = job !== null || busy.on;
		t.gauge = gauge();
		t.says = says(bed);
	}

	/** Has the bare hand go to its hole or its plant. */
	function reach(k: number): void {
		const at_ = job?.sowing ? job.sowing.at : null;
		local.set(0.2, -0.22, -0.4);
		let curl = 0.55;
		if (job && at_ !== null && job.waits <= 0) {
			const i = Math.max(0, Math.min(HOLES - 1, Math.floor(at_)));
			const [a, b] = [hole(job.bed, i), hole(job.bed, Math.min(HOLES - 1, i + 1))];
			const f = Math.max(0, Math.min(1, at_ - i));
			local.set(a.x + (b.x - a.x) * f, stands.position.y + 0.17, a.z + (b.z - a.z) * f);
			camera.worldToLocal(local);
			curl = 0.72;
		} else if (job?.pull) {
			const h = hole(job.bed, job.pull.k);
			camera.worldToLocal(local.set(h.x, level(h.x, h.z) + 0.1 + job.pull.p.done * 0.16, h.z)).add(spot.set(0.03, 0.01, 0.05));
			curl = 1;
		}
		local.sub(right.shoulder).clampLength(0, right.reach * 0.96).add(right.shoulder);
		hand.at.lerp(local, k);
		hand.curl += (curl - hand.curl) * k * 0.7;
	}

	/** The plant being pulled, or on its way to the hand. */
	function drift(dt: number): void {
		flies = Math.max(0, flies - dt);
		loose.visible = !!job?.pull || flies > 0;
		if (!loose.visible) return;
		if (job?.pull) {
			const { k, p } = job.pull;
			const b = beds[job.bed];
			loose.geometry = shape(b.crop!, phase(b));
			loose.matrix.copy(lies(job.bed, k, p.done * 0.16, tall(b)));
		} else {
			const f = 1 - flies / FLIES;
			spot.copy(look).multiplyScalar(0.3).add(camera.position).setY(camera.position.y - 0.5);
			spot.lerpVectors(from, spot, f * f);
			loose.matrix.compose(spot, turn.setFromAxisAngle(UP, f * 2), size.setScalar(1 - 0.5 * f));
		}
		loose.matrixWorldNeedsUpdate = true;
	}

	function gauge(): typeof t.gauge {
		if (!job || !busy.ready) return null;
		const { bed, flaws, line, pull, sowing, work } = job;
		const b = beds[bed];
		if (work === 'till') {
			const half = straight(knows()) / 0.5;
			return { heat: Math.max(0, Math.min(1, 0.5 + (line?.f.off ?? 0) / 0.5)), band: { low: 0.5 - half, high: 0.5 + half }, done: (b.furrows[0] + b.furrows[1]) / 2, flaws };
		}
		if (sowing) return { heat: Math.max(0, Math.min(1, 0.5 + sowing.at - Math.max(0, Math.min(HOLES - 1, Math.round(sowing.at))))), band: { low: 0.5 - sowing.near, high: 0.5 + sowing.near }, done: Math.max(0, Math.min(1, sowing.at / HOLES)), flaws };
		if (work === 'water') return { heat: b.wet[at(bed, 0.03) ?? 0], band: { low: WELL, high: DAMP.high }, done: b.wet.filter((w) => w >= WELL).length / HOLES, flaws };
		const band = draws(knows());
		const most = band.high * 1.35;
		return { heat: Math.min(1, (pull?.p.force ?? 0) / most), band: { low: band.low / most, high: band.high / most }, done: pull?.p.done ?? b.holes.filter((h) => h > 1).length / HOLES, flaws };
	}

	function says(bed: number | null): [string, string][] {
		const click = words('keys.click');
		if (job) {
			const { crop, work } = job;
			const what = work === 'till' ? words('prompts.farm_draw') : work === 'sow' ? words('prompts.farm_drop', { crop: nameFor(crop!) }) : work === 'water' ? words('prompts.farm_pour') : words('prompts.farm_pull');
			return [[click, what], ['E', words('prompts.farm_leave')]];
		}
		if (bed === null || asks !== null) return [];
		const b = beds[bed];
		const is = state(b);
		if (is === 'fallow') return [['E', words(pack.tool('hoe') ? 'prompts.farm_till' : 'prompts.farm_no_hoe')]];
		if (is === 'tilled') return [['E', words('prompts.farm_sow')]];
		const slots = { crop: nameFor(b.crop!), much: Math.floor(b.grown * 100) };
		if (is === 'ripe') return [['E', words('prompts.farm_reap', slots)]];
		const dry = b.wet.filter((w) => w < DAMP.low).length;
		return [['E', words(dry > 1 ? 'prompts.farm_dry' : b.wet.some((w) => w > DAMP.high) ? 'prompts.farm_wet' : 'prompts.farm_grows', slots)]];
	}

	return { run, beds, tick: (dt) => beds.forEach((b) => grow(b, dt)) };
}
