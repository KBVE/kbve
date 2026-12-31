import { Color, CylinderGeometry, Group, Mesh, NoColorSpace, Quaternion, SphereGeometry, Vector3, type BufferGeometry, type Scene, type ShaderMaterial } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { stations } from '../benches';
import type { Game, System } from '../game';
import { INKED, box, inkAt, inks, part, tube } from '../gear';
import type { Aim } from '../moves';
import { nameFor } from '../pack';
import { Brewing, type Shade } from '../physick';
import { surface } from '../psx';
import { Shards } from '../shards';
import { words } from '../words';
import { bench, closed, points, type Job } from './worktop';

const whole = (parts: BufferGeometry[]) => mergeGeometries(parts)!;

/** Where things stand on the table, to the side of its middle and toward the player, in metres. */
const MORTAR = new Vector3(0.24, 0, 0.09);
const FLASK = new Vector3(0, 0, 0);
const BOOK = new Vector3(-0.27, 0, 0.07);
/** How high the middle of the flask is, how large it is, and how far it is lifted off the flame, in metres. */
const GLASS = { y: 0.17, r: 0.075, lifts: 0.075 };
/** How far round the mortar the pestle goes, in metres, and how fast, in radians a second. */
const GRINDS = { r: 0.026, by: 9 };
/** How long a hand takes to put something in, in seconds. */
const PUTS = 0.5;
/** How far down the pestle its end is from the hand, in metres. */
const PESTLE = 0.145;
const HELD = new Vector3(0.24, -0.24, -0.42);
const SHOWN = new Vector3(0.1, -0.14, -0.42);
/** How brightly the brew and its picture in the book are lit of themselves, alike, so that they can be told apart by their shade alone. */
const LIT = 0.75;
/** The flask with nothing being brewed in it. */
const EMPTY: Shade = [0.42, 0.47, 0.44];

/** The physick table: its mortar, its flask over a flame, and the book open beside it. */
export function physick(game: Game, scene: Scene): System {
	const { hands, stage } = game;
	const { camera } = stage;
	const { right } = hands;
	const sheet = inks();
	const world = surface({ map: sheet, smooth: true });
	const near = surface({ map: sheet, smooth: true, place: camera.matrixWorld });
	const shaded = (place = false) => surface({ map: sheet, smooth: true, glow: LIT, ...(place && { place: camera.matrixWorld }) });
	const [brew, page, foam, dust, draught] = [shaded(), shaded(), shaded(), surface({ map: sheet, smooth: true }), shaded(true)];

	const still = whole([
		part(box(0.17, 0.014, 0.17), 'yew', [0, 0.007, 0]),
		part(tube(0.026, 0.034, 0.03, 8), 'gold', [0, 0.028, 0]),
		part(tube(0.006, 0.008, 0.012, 5), 'linen', [0, 0.048, 0]),
		...[0, 1, 2].map((k) => part(tube(0.004, 0.005, 0.12, 4), 'dark', [Math.sin(k * 2.1 + 0.5) * 0.068, 0.07, Math.cos(k * 2.1 + 0.5) * 0.068])),
		part(new CylinderGeometry(0.073, 0.073, 0.008, 9, 1, true), 'dark', [0, 0.126, 0]),
		part(tube(0.05, 0.034, 0.055, 9), 'chalk', [MORTAR.x, 0.03, MORTAR.z]),
		part(new CylinderGeometry(0.062, 0.048, 0.03, 9, 1, true), 'chalk', [MORTAR.x, 0.07, MORTAR.z]),
		part(new CylinderGeometry(0.056, 0.038, 0.03, 9, 1, true).scale(-1, 1, 1), 'dark', [MORTAR.x, 0.07, MORTAR.z]),
		part(box(0.25, 0.012, 0.18), 'red', [BOOK.x, 0.026, BOOK.z], [0.24, 0, 0]),
		...[-1, 1].map((s) => part(box(0.115, 0.014, 0.165), 'linen', [BOOK.x + s * 0.059, 0.038, BOOK.z], [0.24, 0, s * 0.07])),
		...[0, 1, 2, 3, 4].map((k) => part(box(0.075 - (k % 2) * 0.02, 0.003, 0.006), 'hide', [BOOK.x - 0.06, 0.062 - k * 0.0062, BOOK.z - 0.05 + k * 0.025], [0.24, 0, 0.07])),
		part(box(0.03, 0.05, 0.03), 'dark', [BOOK.x, 0.01, BOOK.z - 0.07]),
		...[[0.34, -0.1, 'emerald'], [0.27, -0.13, 'vitality'], [-0.16, -0.14, 'sapphire']].map(([x, z, ink]) => part(tube(0.018, 0.022, 0.07, 7), ink as 'emerald', [x as number, 0.035, z as number])),
		...[[0.34, -0.1], [0.27, -0.13], [-0.16, -0.14]].map(([x, z]) => part(tube(0.01, 0.01, 0.018, 5), 'cork', [x, 0.078, z])),
	]);
	const lit = surface({ map: sheet, smooth: true, glow: 1 });
	const burning = whole([part(new CylinderGeometry(0.001, 0.011, 0.045, 6), 'vitality', [0, 0.03, 0]), part(new CylinderGeometry(0.011, 0.005, 0.012, 6), 'gold', [0, 0.002, 0]), part(new CylinderGeometry(0.001, 0.007, 0.026, 5), 'gold', [0, 0.018, 0.005])]);
	(lit.uniforms.uTint.value as Color).setRGB(1.25, 1.25, 1.1);
	const { r } = GLASS;
	const tables = stations().filter((s) => s.kind === 'physick').map(({ at, yaw }) => {
		const [group, glass] = [new Group(), new Group()];
		glass.add(new Mesh(whole([part(tube(0.02, 0.026, 0.07, 8), 'glass', [0, r + 0.022, 0]), part(tube(0.029, 0.026, 0.012, 8), 'glass', [0, r + 0.06, 0])]), world), new Mesh(part(new SphereGeometry(r, 11, 8), 'linen'), brew));
		// The light on the glass.
		glass.add(new Mesh(whole([part(box(0.012, 0.03, 0.004), 'linen', [-0.034, 0.03, r * 0.82], [-0.35, -0.42, 0.35]), part(box(0.007, 0.01, 0.004), 'linen', [-0.045, 0.002, r * 0.83], [0, -0.55, 0])]), world));
		glass.position.y = GLASS.y;
		const swatch = new Mesh(part(box(0.082, 0.006, 0.085), 'linen'), page);
		swatch.position.set(BOOK.x + 0.06, 0.051, BOOK.z);
		swatch.rotation.set(0.24, 0, 0.07);
		const powder = new Mesh(part(new CylinderGeometry(0.043, 0.03, 0.022, 8), 'linen'), dust);
		powder.position.set(MORTAR.x, 0.062, MORTAR.z);
		powder.visible = false;
		const bits = Array.from({ length: 7 }, (_, k) => {
			const m = new Mesh(part(box(0.018, 0.01, 0.012), k % 2 ? 'malachite' : 'cloth'), world);
			m.position.set(MORTAR.x + Math.cos(k * 2.4) * (0.008 + k * 0.004), 0.078, MORTAR.z + Math.sin(k * 2.4) * (0.008 + k * 0.004));
			m.visible = false;
			return m;
		});
		const wick = new Mesh(burning, lit);
		wick.scale.setScalar(1.15);
		wick.position.y = 0.052;
		wick.visible = false;
		const foams = Array.from({ length: 12 }, (_, k) => {
			const m = new Mesh(part(new SphereGeometry(0.0075, 4, 3), 'linen'), foam);
			m.userData.own = [((k * 0.618) % 1) * 2 - 1, (k * 0.37) % 1, 0.7 + ((k * 0.29) % 1) * 0.6];
			m.visible = false;
			glass.add(m);
			return m;
		});
		group.add(new Mesh(still, world), glass, swatch, powder, ...bits, wick);
		group.position.copy(at);
		group.rotation.y = yaw;
		scene.add(group);
		return { at, group, glass, swatch, powder, bits, wick, foams };
	});

	const tool = new Group();
	const pestle = new Mesh(whole([part(tube(0.013, 0.01, 0.17, 7), 'chalk', [0, 0.05, 0]), part(new SphereGeometry(0.019, 6, 5), 'chalk', [0, 0.135, 0])]), near);
	const pinch = new Mesh(whole([part(box(0.05, 0.05, 0.014), 'linen', [0, 0.05, 0]), part(tube(0.018, 0.018, 0.02, 6), 'hide', [0, 0.03, 0])]), near);
	const vial = new Group();
	vial.add(new Mesh(whole([part(tube(0.014, 0.016, 0.05, 7), 'glass', [0, 0.115, 0]), part(tube(0.011, 0.011, 0.025, 6), 'cork', [0, 0.145, 0])]), near), new Mesh(part(new SphereGeometry(0.043, 8, 6), 'linen', [0, 0.06, 0]), draught));
	for (const m of [pestle, pinch, ...vial.children]) {
		m.frustumCulled = false;
		m.renderOrder = -2;
	}
	tool.add(pestle, pinch, vial);
	tool.visible = false;
	right.grip.add(tool);
	const chips = new Shards(sheet, INKED);
	scene.add(chips.mesh);
	game.later.push(tool, chips.mesh, ...tables.flatMap(({ group, bits, powder, wick, foams }) => [group, ...bits, powder, wick, ...foams]));

	const tint = (look: ShaderMaterial, [red, green, blue]: Shade) => (look.uniforms.uTint.value as Color).setRGB(red * 1.2, green * 1.2, blue * 1.2);
	const dry = new Color();
	const [at, dir] = [new Vector3(), new Vector3()];
	const up = new Vector3(0, 1, 0);
	const dip = new Quaternion();
	/** How far round the pestle is, how long the hand has been putting something in, or null, and how far the flask is lifted. */
	let [round, puts, lifted] = [0, null as number | null, 0];
	const table = (job: Job<Brewing>) => tables.find((t) => t.at === job.station.at)!;
	const rest = () => {
		tint(brew, EMPTY);
		tint(page, [0.5, 0.45, 0.36]);
	};
	rest();

	function begin(job: Job<Brewing>): void {
		[round, puts, lifted] = [0, null, 0];
		const t = table(job);
		tool.visible = pestle.visible = true;
		pinch.visible = vial.visible = false;
		t.powder.visible = true;
		for (const b of t.bits) b.visible = true;
	}

	function end(): void {
		tool.visible = false;
		for (const t of tables) for (const m of [t.powder, t.wick, ...t.bits, ...t.foams]) m.visible = false;
		for (const t of tables) t.glass.position.y = GLASS.y;
		rest();
	}

	const local = (job: Job<Brewing>, x: number, y: number, z: number) => camera.worldToLocal(table(job).group.localToWorld(at.set(x, y, z)));
	/** Where the pestle's end is in the mortar, and the neck of the flask. */
	const foot = (job: Job<Brewing>) => local(job, MORTAR.x + Math.cos(round) * GRINDS.r, 0.066, MORTAR.z + Math.sin(round) * GRINDS.r);
	const neck = (job: Job<Brewing>) => local(job, FLASK.x, GLASS.y + r + 0.07, FLASK.z);

	function aim(job: Job<Brewing>): Aim {
		const { work } = job;
		if (job.made) return closed(game, SHOWN, dir.set(-0.12, 0.98, -0.1), [-0.4, 0, -1]);
		if (!work.ground) {
			// The pestle leans out of the mortar toward the hand that turns it.
			const end = foot(job).clone();
			dir.copy(end).sub(local(job, MORTAR.x + 0.05, 0.22, MORTAR.z + 0.09)).normalize();
			return closed(game, end.addScaledVector(dir, -PESTLE), dir, [-0.6, 0, -0.8]);
		}
		const goes = puts === null ? 0 : Math.sin(Math.min(1, puts / PUTS) * Math.PI);
		const over = local(job, FLASK.x + 0.09, GLASS.y + r + 0.15, FLASK.z + 0.05);
		return closed(game, HELD.clone().lerp(over, goes), dir.set(-0.75, 0.35 - goes * 0.95, -0.5), [-0.3, 0, -1]);
	}

	function show(job: Job<Brewing>, dt: number, now: number, beat: string | null): void {
		const { work } = job;
		const t = table(job);
		chips.floor = job.station.at.y;
		pestle.position.y = !work.ground ? points(game, tool, foot(job)) - PESTLE : 0;
		if (work.ground && !job.made) points(game, tool, neck(job));
		if (job.made) points(game, tool, at.set(0, 1, 0.01).applyQuaternion(dip.copy(camera.quaternion).invert()).add(right.grip.getWorldPosition(dir)));
		const grinding = !work.ground;
		if (grinding && job.trade.holds) {
			round += dt * GRINDS.by;
			if (Math.floor(round / 2.1) !== Math.floor((round - dt * GRINDS.by) / 2.1)) chips.burst(t.group.localToWorld(at.set(MORTAR.x, 0.09, MORTAR.z)), up, 1, inkAt('malachite'), 0.12);
		}
		if (beat === 'ground' || beat === 'dust' || beat === 'adds' || beat === 'early' || beat === 'late') puts = 0;
		if (puts !== null) {
			const was = puts;
			puts += dt;
			if (was < PUTS * 0.5 && puts >= PUTS * 0.5) chips.burst(t.group.localToWorld(at.set(0, GLASS.y + r + 0.1, 0)), up, 5, inkAt('malachite'), 0.12);
			if (puts > PUTS) puts = null;
		}
		pestle.visible = grinding;
		pinch.visible = !grinding && !job.made;
		vial.visible = job.made && work.finished;
		// What is in the mortar goes from leaf to paste to dust.
		t.powder.visible = grinding;
		t.powder.scale.y = 0.4 + work.fine * 0.7;
		(dust.uniforms.uTint.value as Color).setHex(0x4c6a34, NoColorSpace).lerp(dry.setHex(work.fine > 0.7 ? 0xd8dca0 : 0xa8b468, NoColorSpace), work.fine);
		t.bits.forEach((b, k) => {
			b.visible = grinding && work.fine < 0.25 + k * 0.08;
			b.rotation.y = k + round * 0.4;
		});
		t.wick.visible = work.ground && !job.made;
		t.wick.rotation.set(0.12 * Math.sin(now * 5.1), 0, 0.12 * Math.sin(now * 6.3));
		t.wick.scale.set(1.15, 1.15 + 0.2 * Math.sin(now * 9) * Math.sin(now * 3.7), 1.15);
		lifted += ((work.ground && !work.lit ? 1 : 0) - lifted) * (1 - Math.exp(-dt * 9));
		t.glass.position.y = GLASS.y + GLASS.lifts * lifted;
		tint(brew, grinding ? EMPTY : work.shade);
		tint(page, work.wants);
		tint(draught, work.shades[work.shades.length - 1]);
		(foam.uniforms.uTint.value as Color).copy(brew.uniforms.uTint.value).lerp(dry.setRGB(1, 1, 0.94), 0.4);
		for (const m of t.foams) {
			const [aside, own, pace] = m.userData.own as [number, number, number];
			m.visible = !grinding && !job.made && work.boil > 0.12;
			const y = ((now * pace * (0.35 + work.boil) + own) % 1) * 1.7 - 0.9;
			const turn = aside * 1.1;
			const wide = Math.sqrt(Math.max(0, 1 - y * y)) * r * 1.01;
			m.position.set(Math.sin(turn) * wide, y * r * 1.01, Math.cos(turn) * wide);
			m.scale.setScalar(Math.max(0.01, work.boil * 1.5 * Math.min(1, (0.85 - Math.abs(y)) * 5)));
		}
	}

	const keyed = ({ a, work }: Job<Brewing>): [string, string][] => {
		if (!work.ground) return [[words('keys.hold', { key: words('keys.mouse') }), words('prompts.brew_grind', { item: nameFor(a.inputs![0].item_ref) })]];
		const next = a.inputs![work.at + 1];
		return [[words('keys.click'), next ? words('prompts.brew_add', { item: nameFor(next.item_ref) }) : words('prompts.brew_draw')], ['R', words(work.lit ? 'prompts.brew_lift' : 'prompts.brew_lower')]];
	};

	const work = bench<Brewing>(game, {
		skill: 'alchemy',
		kinds: ['physick'],
		makes: (a, level) => new Brewing(a, level),
		prompt: { physick: 'prompts.brew_table' },
		line: 'talk.bench.brew',
		says: keyed,
		told: { ground: 'news.brew_ground', dust: 'news.brew_dust', coarse: 'news.brew_coarse', adds: 'news.brew_adds', early: 'news.brew_early', late: 'news.brew_late', turns: 'news.brew_turns' },
		lost: 'news.brew_lost',
		shows: { begin, aim, show, end },
	});

	return (dt, now) => {
		for (const t of tables) t.group.visible = work.near(t.at);
		chips.update(dt, camera.position);
		work.run(dt, now);
	};
}
