import { BoxGeometry, Color, CylinderGeometry, Group, Mesh, NoColorSpace, SphereGeometry, Vector3, type BufferGeometry, type Scene, type ShaderMaterial } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { stations, type Bench } from '../benches';
import type { Glow } from '../brands';
import { Baking, GOLDEN, Milling, Packing, Roasting, Smoking, Stewing, cooks, wayOf, type Cooking, type Way } from '../cookery';
import { fire, flame } from '../fire';
import type { Game, System } from '../game';
import { INKED, box, inkAt, inks, part, tube } from '../gear';
import type { Triple } from '../arms';
import type { Aim } from '../moves';
import { itemdb } from '../rows';
import { nameFor } from '../pack';
import { surface } from '../psx';
import { Shards } from '../shards';
import { actions, type Action } from '../skill';
import { plume, smoke } from '../smoke';
import { words } from '../words';
import { bench, closed, points, type Job } from './worktop';

const whole = (parts: BufferGeometry[]) => mergeGeometries(parts)!;
const half = Math.PI;

/** Where the hand has what it cooks on, in the camera's space, and with what is ready held up to be seen. */
const HELD = new Vector3(0.13, -0.25, -0.42);
/** Which way the knuckles are, for the arm to come from the side. */
const KNUCKLES: Triple = [-0.8, -0.3, -0.5];
const SHOWN = { hand: new Vector3(0.15, -0.23, -0.44), to: new Vector3(-0.02, -0.12, -0.8) };
/** How high over the fire each is held, up from it and down to it, in metres. */
const OVER: Record<Way, [up: number, down: number]> = { spit: [0.62, 0.36], pan: [0.55, 0.3], smoke: [0.6, 0.6], pot: [0.5, 0.42], oven: [0.27, 0.27], quern: [0, 0], packs: [0.7, 0.62] };
/** How far this side of the middle of a fire the work is, clear of what hangs over it, in metres. */
const NEARER = 0.26;
/** How large the fire is under each, beside a torch's. */
const BURNS: Record<Way, number> = { spit: 0.8, pan: 0.62, smoke: 0, pot: 0.62, oven: 0.85, quern: 0, packs: 0.55 };
/** How far to either side of the fire the smoke drifts, in metres. */
const DRIFTS = 0.62;
/** Where a pot's rim is over the fire, how wide it is, and how large the ladle's round in it, in metres. */
const POT = { y: 0.46, r: 0.17, stir: 0.085 };
/** The quern: how high its stones are, how far out its handle stands and how high, in metres. */
const QUERN = { low: 0.075, high: 0.06, r: 0.18, handle: 0.13, peg: 0.09 };
/** How long food takes to be turned, in seconds. */
const TURNS = 0.22;
/** How long the ladle is from the hand to its bowl, in metres. */
const LADLE = 0.55;

/** What food is like raw, golden and burnt, a colour each. */
const LOOKS: Record<string, [raw: number, golden: number]> = {
	meat: [0xa8484a, 0xb06a2c],
	salmon: [0xe0907c, 0xc8783a],
	'raw-trout': [0x9a9a88, 0xb07c40],
	perch: [0x7c8a58, 0xc89040],
	'raw-shrimp': [0x8c98a0, 0xf08050],
	egg: [0xe8e8dc, 0xfff4dc],
	flour: [0xe8d8b4, 0xc07830],
};
const BURNT = new Color().setHex(0x1c120c, NoColorSpace);
const SMOKED = new Color().setHex(0x7a3c1c, NoColorSpace);
/** What goes in a pot, raw and tender. */
const STEWED: Record<string, [raw: number, tender: number]> = { meat: [0xc04040, 0x7a4424], carrot: [0xff8020, 0xd87828], greens: [0x58b838, 0x5a7030], porcini: [0xd8b88c, 0x8a5a34], herb: [0x4aa040, 0x4c6a30] };

/** The hearth's cooking, the pot, the loaf and the quern: what is seen of them and of the hand at them. */
export function kitchen(game: Game, scene: Scene): System {
	const { hands, stage } = game;
	const { camera } = stage;
	const { right } = hands;
	const sheet = inks();
	const near = () => surface({ map: sheet, smooth: true, place: camera.matrixWorld });
	const far = () => surface({ map: sheet, smooth: true });
	const [held, world] = [near(), far()];

	// What is held: its handle at the hand, and what is on it further up, which turns.
	const tool = new Group();
	tool.visible = false;
	right.grip.add(tool);
	const mesh = (g: BufferGeometry, look: ShaderMaterial, on: Group) => {
		const m = new Mesh(g, look);
		m.frustumCulled = false;
		m.renderOrder = -2;
		on.add(m);
		return m;
	};
	// Lit a little of itself, for a fire's own red would hide how brown it is.
	const sides = Array.from({ length: 4 }, () => surface({ map: sheet, smooth: true, place: camera.matrixWorld, glow: 0.4 }));
	const food = new Group();
	tool.add(food);
	const long = 1.3;
	const rod = mesh(whole([part(tube(0.004, 0.005, long, 5), 'iron', [0, long / 2 - 0.1, 0]), part(tube(0.012, 0.013, 0.13, 6), 'yew', [0, 0, 0])]), held, tool);
	const lies = (shapes: BufferGeometry[][], ...rest: BufferGeometry[]) => {
		const g = new Group();
		shapes.forEach((s, k) => mesh(whole(s), sides[k], g));
		if (rest.length) mesh(whole(rest), held, g);
		food.add(g);
		return g;
	};
	/** A quarter of a round of meat, the first of them toward -z. */
	const wedge = (k: number) => new SphereGeometry(1, 3, 7, -half / 4 - (k + 1) * (half / 2) + half, half / 2);
	const slab = (k: number, r: number) => new SphereGeometry(r, 6, 6, k ? 0 : half, half);
	const fish = [0, 1].map((k) => {
		const out = k ? 1 : -1;
		return [part(slab(k, 1), 'linen', [0, 0, 0], [0, 0, 0], [0.052, 0.15, 0.03]), part(new CylinderGeometry(0.06, 0.012, 0.07, 3), 'linen', [0, -0.165, out * 0.004], [Math.PI, 0, 0], [0.8, 1, 0.14]), part(box(0.006, 0.09, 0.006), 'leather', [0.018, 0.02, out * 0.028]), part(box(0.006, 0.09, 0.006), 'leather', [-0.018, 0, out * 0.028]), part(box(0.01, 0.01, 0.006), 'dark', [0.014, 0.11, out * 0.022])];
	});
	const shrimp = [0, 1].map((k) => [-0.075, 0, 0.075].flatMap((y) => [0, 1, 2].map((i) => part(slab(k, 1), 'linen', [Math.cos(i * 1.15 - 0.6) * 0.036 - 0.018, y + Math.sin(i * 1.15 - 0.6) * 0.03 - 0.014, 0], [0, 0, i * 1.15 - 0.6], [0.017 - i * 0.003, 0.026, 0.018 - i * 0.003]))));
	const plates: Record<string, Group> = {
		meat: lies([0, 1, 2, 3].map((k) => [part(wedge(k), 'linen', [0, 0, 0], [0, 0, 0], [0.085, 0.115, 0.08])]), part(tube(0.012, 0.012, 0.09, 5), 'linen', [0.02, 0.115, 0.01], [0, 0, -0.2]), part(new SphereGeometry(0.02, 5, 4), 'linen', [0.03, 0.16, 0.01])),
		fish: lies(fish),
		shrimp: lies(shrimp),
		egg: lies(
			[0, 1].map((k) => [part(new CylinderGeometry(0.078, 0.082, 0.007, 9), 'linen', [0, 0, k ? 0.004 : -0.004], [half / 2, 0, 0], [1, 1, 0.86]), part(new CylinderGeometry(0.03, 0.03, 0.008, 6), 'linen', [0.05, 0.034, k ? 0.004 : -0.004], [half / 2, 0, 0])]),
			part(new SphereGeometry(0.03, 7, 5), 'gold', [0.008, -0.004, 0.006], [0, 0, 0], [1, 1, 0.75]),
		),
		loaf: lies([0, 1].map((k) => [part(new SphereGeometry(1, 6, 5, k ? 0 : half, half, 0, half / 2).rotateX(half / 2), 'linen', [0, 0, 0], [0, 0, 0], [0.085, 0.125, 0.085]), ...[0.03, 0.08].map((y) => part(box(0.075 - y * 0.3, 0.008, 0.008), 'crumb', [0, (k ? -1 : 1) * y, 0.082 - y * 0.28], [(k ? 1 : -1) * y * 4, 0, 0.35]))])),
	};
	const pan = mesh(whole([part(new CylinderGeometry(0.135, 0.115, 0.03, 12, 1, true).scale(-1, 1, 1), 'dark', [0, 0, 0], [half / 2, 0, 0]), part(new CylinderGeometry(0.137, 0.117, 0.03, 12, 1, true), 'steel', [0, 0, 0], [half / 2, 0, 0]), part(new CylinderGeometry(0.117, 0.117, 0.006, 12), 'dark', [0, 0, -0.014], [half / 2, 0, 0])]), held, tool);
	const peel = mesh(whole([part(box(0.23, 0.32, 0.012), 'hide'), part(box(0.04, 0.8, 0.016), 'yew', [0, -0.52, 0])]), held, tool);
	const ladle = mesh(whole([part(tube(0.006, 0.007, 0.6, 5), 'yew', [0, 0.24, 0]), part(new SphereGeometry(0.032, 6, 4), 'yew', [0, 0.55, 0], [0, 0, 0], [1, 1, 0.6])]), held, tool);
	const tray = mesh(whole([part(box(0.26, 0.2, 0.06), 'yew'), part(box(0.23, 0.17, 0.05), 'crust', [0, 0, 0.012])]), held, tool);
	const lid = mesh(whole([part(box(0.27, 0.21, 0.02), 'yew'), part(box(0.05, 0.05, 0.02), 'hide', [0, 0, 0.018])]), held, tool);

	for (const m of [tray, lid]) m.scale.setScalar(0.65);

	// What stands at the fire.
	const blaze = new Mesh(flame(), fire());
	const pot = new Group();
	const { r } = POT;
	const shell = new Mesh(whole([part(new CylinderGeometry(r, r * 0.72, 0.2, 11, 1, true), 'dark', [0, -0.1, 0]), part(new CylinderGeometry(r * 0.97, r * 0.7, 0.2, 11, 1, true).scale(-1, 1, 1), 'steel', [0, -0.1, 0]), part(tube(r * 0.72, r * 0.5, 0.03, 11), 'dark', [0, -0.21, 0]), part(new CylinderGeometry(r * 1.06, r * 1.03, 0.022, 11, 1, true), 'steel', [0, -0.008, 0]), ...[-1, 1].map((s) => part(box(0.012, 0.75, 0.012), 'dark', [s * r * 0.55, 0.36, 0], [0, 0, s * 0.27]))]), world);
	const stewed = () => surface({ map: sheet, smooth: true, glow: 0.35 });
	const broth = stewed();
	const liquid = new Mesh(part(new CylinderGeometry(r * 0.93, r * 0.93, 0.004, 11), 'linen'), broth);
	liquid.position.y = -0.045;
	pot.add(shell, liquid);
	const chunks = Array.from({ length: 3 }, (_, i) => {
		const look = stewed();
		return { look, all: Array.from({ length: 4 }, (_, k) => {
			const m = new Mesh(part([new BoxGeometry(0.05, 0.03, 0.042), new CylinderGeometry(0.02, 0.02, 0.016, 6), new BoxGeometry(0.058, 0.006, 0.036)][i], 'linen'), look);
			m.userData.turn = i * 2.1 + k * (half / 2) + 0.4;
			m.userData.out = 0.055 + ((i * 3 + k * 5) % 4) * 0.022;
			pot.add(m);
			return m;
		}) };
	});
	const bubble = far();
	const bubbles = Array.from({ length: 9 }, (_, k) => {
		const m = new Mesh(part(new SphereGeometry(0.018, 5, 3, 0, half * 2, 0, half / 2), 'linen'), bubble);
		m.userData.at = [Math.cos(k * 2.4) * (0.03 + 0.012 * k), Math.sin(k * 2.4) * (0.03 + 0.012 * k), k * 0.37];
		pot.add(m);
		return m;
	});
	const plumes = new Mesh(plume(), smoke());
	const embers = new Mesh(whole(Array.from({ length: 9 }, (_, k) => part(box(0.07, 0.03, 0.05), k % 3 ? 'red' : 'vitality', [Math.cos(k * 2.4) * 0.03 * Math.sqrt(k), 0.02, Math.sin(k * 2.4) * 0.03 * Math.sqrt(k)], [0, k, 0]))), surface({ map: sheet, glow: 0.9, smooth: true }));
	for (const o of [blaze, plumes]) o.frustumCulled = false;
	const chips = new Shards(sheet, INKED);
	const heat: Glow = { at: new Vector3(), lit: 0 };

	// The querns, which stand where they are whether they are worked or not.
	const stone = whole([part(new CylinderGeometry(QUERN.r, QUERN.r * 0.94, QUERN.high, 12), 'chalk', [0, QUERN.high / 2, 0]), part(tube(0.035, 0.035, 0.006), 'dark', [0, QUERN.high + 0.001, 0]), part(tube(0.012, 0.014, QUERN.peg, 6), 'yew', [0, QUERN.high + QUERN.peg / 2, QUERN.handle]), ...[0, 1, 2].map((k) => part(box(0.006, 0.004, 0.1), 'iron', [Math.sin(k * 2.1 + 1) * 0.1, QUERN.high, Math.cos(k * 2.1 + 1) * 0.1], [0, k * 2.1 + 1, 0]))]);
	const bed = whole([part(new CylinderGeometry(QUERN.r * 1.12, QUERN.r * 1.2, QUERN.low, 12), 'chalk', [0, QUERN.low / 2, 0]), part(box(0.5, 0.02, 0.46), 'yew', [0, 0.01, 0])]);
	const querns = stations().filter((s) => s.kind === 'quern').map(({ at, yaw }) => {
		const [group, top] = [new Group(), new Mesh(stone, world)];
		const meal = new Mesh(part(new CylinderGeometry(QUERN.r * 1.1, QUERN.r * 1.3, 0.02, 12), 'linen'), world);
		meal.position.y = 0.03;
		meal.visible = false;
		top.position.y = QUERN.low + 0.004;
		group.add(new Mesh(bed, world), top, meal);
		group.position.copy(at);
		group.rotation.y = yaw;
		scene.add(group);
		return { group, top, meal, at };
	});
	const stands = [blaze, pot, plumes, embers];
	for (const o of stands) o.visible = false;
	scene.add(...stands, chips.mesh);
	game.later.push(tool, ...stands, ...querns.flatMap((q) => [q.group, q.meal]), chips.mesh);

	let plate: Group | null = null;
	let [turned, stirred, press, sunk] = [0, 0, 0, 0];
	const up = new Vector3(0, 1, 0);
	const [to, side, dir] = [new Vector3(), new Vector3(), new Vector3()];
	const tint = (look: ShaderMaterial, by: Color) => (look.uniforms.uTint.value as Color).copy(by);
	const [c, d] = [new Color(), new Color()];
	/** The colour of a side so brown. */
	const browned = ([raw, golden]: [number, number], much: number): Color => {
		const t = much / GOLDEN;
		return t < 1 ? c.setHex(raw, NoColorSpace).lerp(d.setHex(golden, NoColorSpace), t ** 1.4) : c.setHex(golden, NoColorSpace).lerp(BURNT, Math.min(1, ((much - GOLDEN) / (1 - GOLDEN)) * 1.25));
	};
	/** The foot of the fire on the player's side of it. */
	const foot = (at: Vector3): Vector3 => to.set(camera.position.x - at.x, 0, camera.position.z - at.z).normalize().multiplyScalar(NEARER).add(at);
	const over = ({ station, work, a }: Job<Cooking>): Vector3 => {
		const [high, low] = OVER[wayOf(a)];
		const down = work instanceof Roasting ? work.near : 0;
		return foot(station.at).add(side.set(0, high + (low - high) * down, 0));
	};
	/** Where what is held has its far end, in the camera's space. */
	const goal = (job: Job<Cooking>): Vector3 => {
		const { made, station, work } = job;
		if (work instanceof Packing) return to.set(0, -0.08, -0.6);
		if (made && !(work instanceof Stewing)) return to.copy(SHOWN.to);
		// It goes where the player looks.
		if (work instanceof Smoking) return to.set(0, 0.12, -camera.position.distanceTo(station.at) * 0.72);
		if (work instanceof Stewing) return camera.worldToLocal(to.copy(pot.position).add(side.set(Math.cos(stirred) * POT.stir, -0.07, Math.sin(stirred) * POT.stir)));
		return camera.worldToLocal(over(job));
	};

	function begin({ a, station, work }: Job<Cooking>): void {
		const way = wayOf(a);
		[turned, stirred, press, sunk] = [0, 0, 0, 0];
		const from = a.inputs?.[0].item_ref ?? '';
		plate = way === 'spit' || way === 'smoke' ? (from === 'meat' ? plates.meat : from === 'raw-shrimp' ? plates.shrimp : plates.fish) : way === 'pan' ? plates.egg : way === 'oven' ? plates.loaf : null;
		for (const p of Object.values(plates)) p.visible = p === plate;
		food.rotation.set(0, 0, 0);
		food.position.set(0, 0, 0);
		rod.visible = way === 'spit' || way === 'smoke' || way === 'pan';
		pan.visible = way === 'pan';
		peel.visible = way === 'oven';
		ladle.visible = way === 'pot';
		tray.visible = lid.visible = way === 'packs';
		tool.visible = way !== 'quern';
		blaze.visible = BURNS[way] > 0;
		pot.visible = way === 'pot';
		plumes.visible = embers.visible = way === 'smoke';
		blaze.position.copy(way === 'pot' || way === 'oven' ? foot(station.at) : station.at);
		blaze.scale.setScalar(BURNS[way] || 1);
		embers.position.copy(station.at);
		pot.position.copy(foot(station.at)).y += POT.y;
		if (work instanceof Milling) for (const q of querns) q.meal.visible = q.at === station.at;
	}

	function end(): void {
		tool.visible = false;
		for (const o of stands) o.visible = false;
		for (const q of querns) q.meal.visible = false;
		plate = null;
	}

	function aim(job: Job<Cooking>): Aim {
		const { station, work } = job;
		if (work instanceof Milling) {
			const q = querns.find((q) => q.at === station.at)!;
			const at = camera.worldToLocal(q.top.localToWorld(to.set(0, QUERN.high + QUERN.peg * 0.55, QUERN.handle)));
			return closed(game, at, dir.set(-0.35, 0.9, -0.1), [-0.2, 0, -1]);
		}
		const at = goal(job);
		if (work instanceof Packing) return closed(game, side.copy(at).add(dir.set(0.11, -0.03, 0.03)), dir.set(-0.2, 0.9, -0.3), [-0.6, 0, -0.8]);
		const from = job.made ? SHOWN.hand : HELD;
		dir.copy(at).sub(from).normalize();
		// The ladle is as long as it is: the hand comes to where its end is in the pot.
		return closed(game, work instanceof Stewing ? side.copy(at).addScaledVector(dir, -LADLE) : from, dir, KNUCKLES);
	}

	function show(job: Job<Cooking>, dt: number, now: number, beat: string | null): void {
		const { a, made, station, work } = job;
		const ref = a.inputs?.[0].item_ref ?? '';
		const lit = BURNS[wayOf(a)];
		heat.at.copy(station.at).y += 0.3;
		heat.lit = lit ? 0.75 + 0.1 * Math.sin(now * 11) * Math.sin(now * 7.3) : work instanceof Smoking ? 0.3 : 0;
		if (heat.lit) game.fires.push(heat);
		const y = work instanceof Milling ? 0 : points(game, tool, goal(job));
		ladle.position.y = y - LADLE;
		if (work instanceof Roasting || work instanceof Baking) {
			const n = work.sides.length;
			const goes = work.at * ((half * 2) / n);
			const left = ((((goes - turned) % (half * 2)) + half * 2) % (half * 2));
			if (left > 1e-3) turned += Math.min(left, (dt / TURNS) * ((half * 2) / n));
			const hop = left > 1e-3 && work instanceof Roasting && plate === plates.egg ? Math.sin((left / half) * half) * 0.16 : 0;
			if (work instanceof Baking) food.rotation.set(0, 0, turned);
			else food.rotation.set(0, -turned, 0);
			const look = LOOKS[ref] ?? LOOKS.meat;
			work.sides.forEach((s, k) => tint(sides[k], browned(look, s)));
			food.position.set(0, y, (plate === plates.egg ? 0.004 : plate === plates.loaf ? 0.006 : 0) + hop);
			// Dough rises as it bakes.
			food.scale.setScalar(1);
			if (work instanceof Baking) food.scale.z = 0.4 + 0.3 * Math.min(1, (work.sides[0] + work.sides[1]) / 0.8);
			pan.position.y = peel.position.y = y;
			if (work instanceof Roasting) blaze.scale.setScalar(lit * (0.75 + 0.35 * work.flare));
			if (beat === 'chars') chips.burst(over(job), up, 6, inkAt('dark'), 0.35);
		} else if (work instanceof Smoking) {
			food.position.set(0, y, 0);
			food.rotation.set(0, 0, 0);
			food.scale.setScalar(1);
			const much = made && work.finished ? 1 : work.done;
			for (const s of sides) tint(s, c.setHex(LOOKS.salmon[0], NoColorSpace).lerp(SMOKED, much));
			side.set(1, 0, 0).applyQuaternion(camera.quaternion).setY(0).normalize();
			plumes.position.copy(foot(station.at)).addScaledVector(side, (work.smoke - 0.5) * DRIFTS * 2 * 0.72);
			embers.position.copy(plumes.position);
		} else if (work instanceof Stewing) {
			if (beat === 'stirs') sunk = half * 2;
			const turn = Math.min(sunk, dt * 9);
			sunk -= turn;
			stirred += turn;
			const soft = work.parts.reduce((n, p) => n + Math.min(1, p.soft), 0) / work.parts.length;
			tint(broth, c.setHex(0xa09468, NoColorSpace).lerp(d.setHex(0x7a4a20, NoColorSpace), soft).lerp(BURNT, work.stuck ** 3 * 0.6));
			tint(bubble, c.lerp(d.setHex(0xfff0d0, NoColorSpace), 0.35));
			bubbles.forEach((m) => {
				const [x, z, own] = m.userData.at as [number, number, number];
				const t = (now * (0.8 + work.stuck * 0.9) + own * 3) % 1;
				m.position.set(x, -0.045, z);
				m.scale.setScalar(Math.max(0.01, t < 0.85 ? t * (0.7 + work.stuck) : 0.01));
			});
			chunks.forEach(({ look, all }, i) => {
				const p = work.parts[i];
				const [raw, tender] = STEWED[p?.ref ?? ''] ?? [0xd8c090, 0x9a7a48];
				if (p) tint(look, c.setHex(raw, NoColorSpace).lerp(d.setHex(tender, NoColorSpace), Math.min(1, p.soft)).lerp(BURNT, Math.max(0, Math.min(0.6, (p.soft - 1.05) * 2))));
				for (const m of all) {
					m.visible = !!p?.in;
					const turn = m.userData.turn + stirred * (0.6 + m.userData.out * 3);
					m.position.set(Math.cos(turn) * m.userData.out, -0.04 + Math.sin(now * 5 + m.userData.turn * 3) * 0.004 - (p ? p.soft * 0.006 : 0), Math.sin(turn) * m.userData.out);
					m.rotation.set(Math.sin(now * 3 + m.userData.turn) * 0.2, -turn, 0);
				}
			});
			if (beat === 'drops') chips.burst(to.copy(pot.position), up, 5, inkAt('crumb'), 0.25);
		} else if (work instanceof Milling) {
			const q = querns.find((q) => q.at === station.at)!;
			// It passes the player's hand where it is best pushed.
			const by = Math.atan2(camera.position.x - q.at.x, camera.position.z - q.at.z) + 0.5;
			q.top.rotation.y = by - q.group.rotation.y + (work.turn - (work.band.low + work.band.high) / 2) * half * 2;
			q.top.updateWorldMatrix(true, false);
			q.meal.scale.set(0.8 + 0.3 * work.gauge.done, 1 + work.gauge.done, 0.8 + 0.3 * work.gauge.done);
			chips.floor = q.at.y;
			if (beat) chips.burst(to.copy(q.at).setY(q.at.y + 0.06), up, beat === 'grinds' ? 9 : 4, inkAt(beat === 'grinds' ? 'linen' : 'chalk'), 0.22);
			if (beat === 'jolts') game.jolt.z += 0.02;
		} else if (work instanceof Packing) {
			press += (work.done - press) * (1 - Math.exp(-dt * 14));
			tray.position.set(0, y, 0);
			lid.position.set(0, y, 0.08 - 0.05 * press);
		}
		if (work instanceof Roasting || work instanceof Baking || work instanceof Stewing || work instanceof Smoking) chips.floor = station.at.y - 0.05;
	}

	const keyed = ({ work }: Job<Cooking>): [string, string][] => {
		const click = words('keys.click');
		if (work instanceof Roasting) return [[words('keys.hold', { key: words('keys.mouse') }), words('prompts.cook_near')], ['R', words('prompts.cook_turn')]];
		if (work instanceof Smoking) return [[words('keys.mouse'), words('prompts.cook_smoke')]];
		if (work instanceof Stewing) return [...work.parts.map((p, k): [string, string] | null => (p.in ? null : [String(k + 1), words('prompts.cook_drop', { item: nameFor(p.ref) })])).filter((s) => s !== null), [click, words('prompts.cook_stir')]];
		if (work instanceof Milling) return [[click, words('prompts.cook_push')]];
		if (work instanceof Baking) return [[click, words('prompts.cook_draw')], ['R', words('prompts.cook_turn')]];
		return [[click, words('prompts.cook_press')]];
	};

	/** What is only packed, of what the player has any of. */
	const packed = (at: Bench): Action[] => (at === 'hearth' ? actions('cooking').filter((a) => wayOf(a) === 'packs' && [...(a.inputs ?? []), ...(a.outputs ?? [])].every((i) => i.item_ref in itemdb) && a.inputs!.some((i) => game.pack.count(i.item_ref as never))) : []);

	const work = bench<Cooking>(game, {
		skill: 'cooking',
		kinds: ['hearth', 'quern'],
		more: packed,
		makes: cooks,
		prompt: { hearth: 'prompts.cook_hearth', quern: 'prompts.cook_quern' },
		line: 'talk.bench.cook',
		says: keyed,
		told: { chars: 'news.cook_chars', dries: 'news.cook_dries', mush: 'news.cook_mush', catches: 'news.cook_catches', jolts: 'news.cook_jolts', pale: 'news.cook_pale' },
		lost: 'news.cook_lost',
		shows: { begin, aim, show, end },
	});

	return (dt, now) => {
		for (const q of querns) q.group.visible = work.near(q.at);
		chips.update(dt, camera.position);
		work.run(dt, now);
	};
}
