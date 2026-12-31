import { BoxGeometry, ConeGeometry, CylinderGeometry, DataTexture, Group, Mesh, OctahedronGeometry, PlaneGeometry, RGBAFormat, TorusGeometry, Vector3, type Scene, type ShaderMaterial } from 'three';
import { asked, calm, choices, crafts, ease, free, learns, list, pays, recipes, spends, teaches, trade, wants } from '../craft';
import { place } from '../folk';
import type { Game, System } from '../game';
import { GEAR, INKED, inkAt, inks, part, whole, type Ink } from '../gear';
import { chance } from '../masonry';
import type { Laid } from '../grid';
import type { Talk } from '../keeper';
import { dress } from '../menu';
import { SWORD, bonus, kind, nameFor, sigilOf, slot, type Ref } from '../pack';
import { surface } from '../psx';
import { BLOTS, GLYPHS, Tracing, along, long, type At } from '../rune';
import { Shards } from '../shards';
import { BREAKS, Holding, Reading, SCORCHES, SPOILS, binds, boundOn, isSigil, takes } from '../sigil';
import type { Action } from '../skill';
import { HAMLET, floor } from '../valley';
import { SOCKET, Waking } from '../waking';
import { words } from '../words';
import { life } from '../wear';
import { Bench } from './bench';

/** Whose table it stands on, where on its plan, how high, and which way it faces from the house's own, in metres and radians. */
const STANDS = { house: 3, u: -0.32, v: -6.02, y: 0.86, yaw: Math.PI };
/** How near one has to be to set to it, how far off it is drawn, in metres, and how near the middle of the view, as a cosine. */
const REACH = 1.7;
const SEEN = 24;
const FACED = 0.75;
/** How far its board leans back, in radians, how high its middle is over the table, and half the page, in metres. */
const SLOPE = 0.72;
const HIGH = 0.17;
const HALF = 0.15;
/** How many dots the page has to a side, and what it and what is on it are coloured. */
const DOTS = 128;
const PAPER = [188, 170, 134];
const INK = [34, 26, 40];
const PALE = [150, 116, 92];
const STARTS = [176, 40, 30];
const UP = new Vector3(0, 1, 0);

/** The stones the sigils are set with, for the light they give. */
const LIGHTS: Record<string, Ink> = { 'sigil-of-the-edge': 'ruby', 'sigil-of-the-spider': 'ruby', 'sigil-of-the-ward': 'emerald', 'sigil-of-the-shade': 'emerald', 'sigil-of-the-well': 'azure', 'sigil-of-the-tide': 'azure' };

/** The stone each staff wakes with. */
const WOKEN: Record<string, Ink> = { 'set-ash-staff': 'crystal', 'set-ember-staff': 'ruby', 'set-rime-staff': 'sapphire', 'set-wardens-staff': 'diamond' };

/** What a page looks like with so much of a glyph on it. */
function written(data: Uint8Array, work: Tracing | null, blots: readonly At[]): void {
	for (let i = 0; i < DOTS * DOTS; i++) {
		const [x, y] = [i % DOTS, Math.floor(i / DOTS)];
		const edge = Math.min(x, y, DOTS - 1 - x, DOTS - 1 - y);
		const k = (1 - 0.14 * Math.max(0, 1 - edge / 9)) * (0.965 + 0.07 * chance(x >> 1, y >> 1, 7));
		data.set([PAPER[0] * k, PAPER[1] * k, PAPER[2] * k, 255], i * 4);
	}
	const dab = ([u, v]: At, r: number, ink: readonly number[], much: number) => {
		const [cx, cy] = [((u + 1) / 2) * DOTS, ((v + 1) / 2) * DOTS];
		for (let y = Math.max(0, Math.floor(cy - r)); y <= Math.min(DOTS - 1, cy + r); y++)
			for (let x = Math.max(0, Math.floor(cx - r)); x <= Math.min(DOTS - 1, cx + r); x++) {
				if (Math.hypot(x + 0.5 - cx, y + 0.5 - cy) > r) continue;
				const i = (y * DOTS + x) * 4;
				for (let c = 0; c < 3; c++) data[i + c] += (ink[c] - data[i + c]) * much;
			}
	};
	for (const at of blots) for (const [dx, dy, r] of [[0, 0, 5], [0.07, 0.03, 2.4], [-0.05, 0.07, 1.8], [0.02, -0.09, 1.5]]) dab([at[0] + dx, at[1] + dy], r, INK, 0.95);
	if (!work) return;
	const shown = work.shown;
	work.glyph.forEach((s, k) => {
		const all = long(s);
		const drawn = k < work.stroke ? all : k === work.stroke && work.down ? work.at : 0;
		if (shown > 0.02) for (let d = drawn; d < all; d += 0.045) dab(along(s, d), 1.1, PALE, 0.8 * shown);
		for (let d = 0; d < drawn; d += 0.012) dab(along(s, d), 1.9 + 0.35 * Math.sin(d * 4 + k), INK, 0.9);
	});
	const next = work.glyph[work.stroke];
	if (next && !work.down && shown > 0.02) dab(next[0], 3, STARTS, 0.9 * shown);
}

type Mode = 'scribe' | 'bind' | 'break' | 'set';

/** The merchant's lectern: runes and sigils drawn from its book, sigils bound to what is worn, worn-out gear broken down to rune-ash, and crystals set in staffs. */
export function lectern(game: Game, scene: Scene, walled: (at: number) => boolean): System {
	const { feet, me, pack, skills, stage } = game;
	const { camera } = stage;
	const own = trade();
	game.trades.push(own);
	const sheet = inks();
	const drab = surface({ map: sheet, smooth: true });
	const data = new Uint8Array(DOTS * DOTS * 4);
	const page = new DataTexture(data, DOTS, DOTS, RGBAFormat);
	written(data, null, []);
	const paper = surface({ map: page, smooth: true });

	// The book-rest: a sloping board with a lip, on two cheeks, with an open book on it.
	const spot = place(STANDS.house, STANDS.u, STANDS.v);
	const stand = new Group();
	stand.position.set(spot.x, floor(STANDS.house) + STANDS.y, spot.z);
	stand.rotation.y = HAMLET[STANDS.house].yaw + STANDS.yaw;
	const slope = new Group();
	slope.position.y = HIGH;
	slope.rotation.x = -SLOPE;
	const leaves = new Mesh(new PlaneGeometry(HALF * 2, HALF * 2), paper);
	leaves.position.z = 0.012;
	slope.add(
		new Mesh(whole([
			part(new BoxGeometry(0.5, 0.42, 0.018), 'hide', [0, 0, -0.03]),
			part(new BoxGeometry(0.5, 0.03, 0.05), 'hide', [0, -0.205, -0.01]),
			part(new BoxGeometry(0.4, 0.33, 0.012), 'leather', [0, 0, -0.012]),
			part(new BoxGeometry(0.37, 0.312, 0.016), 'linen', [0, 0, 0]),
		]), drab),
		leaves,
	);
	stand.add(slope, new Mesh(whole([
		...[-0.21, 0.21].flatMap((x) => [part(new BoxGeometry(0.03, 0.27, 0.05), 'hide', [x, 0.135, -0.14]), part(new BoxGeometry(0.03, 0.05, 0.36), 'hide', [x, 0.025, 0])]),
		part(new BoxGeometry(0.44, 0.03, 0.04), 'hide', [0, 0.2, -0.14]),
		// The ink, beside it.
		part(new CylinderGeometry(0.02, 0.03, 0.045, 7), 'steel', [0.31, 0.022, 0.06]),
		part(new CylinderGeometry(0.014, 0.014, 0.004, 7), 'dark', [0.31, 0.046, 0.06]),
	]), drab));
	scene.add(stand);
	stand.updateMatrixWorld(true);
	const out = new Vector3(0, 0, 1).transformDirection(slope.matrixWorld);
	const up = new Vector3(0, 1, 0).transformDirection(slope.matrixWorld);
	const middle = leaves.getWorldPosition(new Vector3()).addScaledVector(out, 0.002);

	const quill = whole([part(new CylinderGeometry(0.0035, 0.006, 0.15, 5), 'linen', [0, 0.055, 0]), part(new ConeGeometry(0.0045, 0.024, 5), 'dark', [0, 0.14, 0]), part(new BoxGeometry(0.03, 0.11, 0.003), 'linen', [0.008, -0.06, 0], [0, 0, 0.12]), part(new BoxGeometry(0.014, 0.05, 0.003), 'fur', [0.012, -0.12, 0], [0, 0, 0.2])]);
	const rod = whole([part(new CylinderGeometry(0.004, 0.006, 0.15, 5), 'crust', [0, 0.05, 0]), part(new OctahedronGeometry(0.009), 'gold', [0, 0.135, 0])]);
	const tool = new Mesh(quill, surface({ map: sheet, smooth: true, place: camera.matrixWorld }));
	const bench = new Bench(game, tool, 0.15);

	// What lies on it: the piece, the light and its mark, and the smith's marks.
	const piece = new Mesh(GEAR['chain-mail'](), drab);
	const glows = Object.fromEntries(['ruby', 'emerald', 'azure', 'diamond', 'crystal', 'sapphire'].map((i) => [i, part(new OctahedronGeometry(0.1), i as Ink)]));
	const bright = surface({ map: sheet, glow: 1.1, smooth: true });
	const lit = surface({ map: sheet, glow: 1.4, smooth: true });
	const light = new Mesh(glows.ruby, bright);
	const ring = new Mesh(part(new TorusGeometry(1, 0.07, 4, 20), 'gold'), surface({ map: sheet, glow: 0.5, smooth: true }));
	const socket = new Mesh(ring.geometry, surface({ map: sheet, glow: 0.3, smooth: true }));
	socket.scale.setScalar(SOCKET);
	const dull = surface({ map: sheet, tint: 0x6a5a48, smooth: true });
	const marks = Array.from({ length: 6 }, () => new Mesh(part(new TorusGeometry(0.085, 0.022, 4, 4), 'gold'), dull));
	// They are seen over the piece wherever it bulges, right where the point goes.
	for (const m of [ring, socket, light, ...marks]) {
		m.renderOrder = 3;
		m.position.z = 0.03;
	}
	for (const m of [bright, lit, dull, ring.material as ShaderMaterial, socket.material as ShaderMaterial]) m.depthTest = false;
	bench.board.add(piece, light, ring, socket, ...marks);
	const sparks = new Shards(sheet, INKED);
	scene.add(bench.board, sparks.mesh);
	game.later.push(sparks.mesh);
	const extents = new Map<string, { half: number; middle: Vector3 }>();

	let asks: { mode: Mode | null; page: number; line?: string } | null = null;
	let job: { a: Action; trace?: Tracing; hold?: { work: Holding; sigil: Ref }; read?: { work: Reading; laid: Laid }; wake?: Waking } | null = null;
	let blots: At[] = [];
	let drawn = '';
	const level = () => skills.level('enchanting');

	const before = (): boolean => {
		if (!game.outside || Math.abs(stand.position.y - 0.8 - feet.y) > 0.9) return false;
		const [dx, dz] = [middle.x - feet.x, middle.z - feet.z];
		const far = Math.hypot(dx, dz);
		return far < REACH && (-Math.sin(me.yaw) * dx - Math.cos(me.yaw) * dz) / (far || 1) > FACED && (dx * out.x + dz * out.z) < 0;
	};
	const forged = (ref: string) => ['attack', 'armor', 'health'].some((b) => bonus(ref, b) > 0) && slot(ref) !== undefined;
	const held = (): Ref[] => [...new Set(pack.grid.placed.map(({ item }) => item.item_ref as Ref).filter(isSigil))].sort((a, b) => binds(a).required_level - binds(b).required_level);
	const pieces = (): Laid[] => pack.grid.placed.filter(({ item }) => forged(item.item_ref)).sort((a, b) => Number(!!sigilOf(a.item)) - Number(!!sigilOf(b.item)) || (kind(a.item.item_ref).buy_price ?? 0) - (kind(b.item.item_ref).buy_price ?? 0));

	/** What can be chosen in a mode, each with what it says and does. */
	const all = (mode: Mode): { says: string; does(): string | void }[] => {
		if (mode === 'scribe' || mode === 'set') {
			const known = recipes('enchanting', 'lectern').filter((a) => a.ref.startsWith(`${mode}-`));
			return known.map((a) => {
				const made = a.outputs![0].item_ref;
				const what = nameFor(made);
				return {
					says: level() < a.required_level ? words('talk.smith.low', { what, level: a.required_level }) : words('talk.smith.takes', { what, list: list(a.inputs!.map((i) => ({ ref: i.item_ref, count: i.quantity }))) }),
					does: () => {
						if (level() < a.required_level) return words('talk.lectern.too_low', { level: a.required_level });
						const short = wants(a, (ref) => pack.count(ref));
						if (short.length) return words('talk.smith.short', { list: list(short) });
						if (mode === 'set') begin({ a, wake: new Waking(a, level()) }, 'staff-shaft');
						else begin({ a, trace: new Tracing(GLYPHS[made], a, level()) });
					},
				};
			});
		}
		if (mode === 'bind')
			return held().map((sigil) => {
				const a = binds(sigil);
				const on = pack.worn.by_slot[boundOn(sigil)];
				return {
					says: level() < a.required_level ? words('talk.smith.low', { what: nameFor(sigil), level: a.required_level }) : on ? words('talk.lectern.onto', { what: nameFor(sigil), item: nameFor(on.item_ref) }) : nameFor(sigil),
					does: () => {
						if (level() < a.required_level) return words('talk.lectern.too_low', { level: a.required_level });
						if (!on || (boundOn(sigil) === SWORD && pack.bow)) return words('talk.lectern.bare');
						if (sigilOf(on)) return words('talk.lectern.bound', { item: nameFor(on.item_ref), sigil: nameFor(sigilOf(on)!) });
						begin({ a, hold: { work: new Holding(a, ease(a, level())), sigil } }, on.item_ref);
					},
				};
			});
		return pieces().map((laid) => ({
			says: sigilOf(laid.item) ? words('talk.lectern.with', { item: nameFor(laid.item.item_ref), sigil: nameFor(sigilOf(laid.item)!) }) : nameFor(laid.item.item_ref),
			does: () => {
				const short = wants(BREAKS, (ref) => pack.count(ref));
				if (short.length) return words('talk.smith.short', { list: list(short) });
				begin({ a: BREAKS, read: { work: new Reading(kind(laid.item.item_ref).rarity ?? 'common', ease(BREAKS, level())), laid } }, laid.item.item_ref);
			},
		}));
	};

	function offer(line?: string): void {
		if (!asks) return;
		const { mode } = asks;
		const { name } = choices(game, 'enchanting', [], words('talk.lectern.name'), '');
		const leave: Talk['choices'][number] = ['E', words('talk.leave')];
		if (!mode) return void (own.talk = { name, line: line ?? words('talk.lectern.line'), choices: [['1', words('talk.lectern.scribe')], ['2', words('talk.lectern.bind')], ['3', words('talk.lectern.break')], ['4', words('talk.lectern.set')], leave] });
		const has = all(mode);
		const shown = has.slice(asks.page * 7, asks.page * 7 + 7);
		own.talk = {
			name,
			line: line ?? (has.length ? words(mode === 'set' ? 'talk.lectern.setting' : mode === 'scribe' ? 'talk.lectern.scribing' : mode === 'bind' ? 'talk.lectern.binding' : 'talk.lectern.breaking') : words(mode === 'bind' ? 'talk.lectern.no_sigils' : 'talk.lectern.no_gear')),
			choices: [...shown.map(({ says }, k): [string, string] => [String(k + 1), says]), ...(has.length > 7 ? [['8', words('talk.smith.more')] as [string, string]] : []), ['9', words('talk.lectern.back')], leave],
		};
	}

	function choose(n: number): void {
		if (!asks!.mode) {
			const mode = (['scribe', 'bind', 'break', 'set'] as const)[n - 1];
			if (!mode) return;
			asks = { mode, page: 0 };
			return offer();
		}
		if (n === 9) {
			asks = { mode: null, page: 0 };
			return offer();
		}
		const has = all(asks!.mode);
		if (n === 8 && has.length > 7) {
			asks!.page = (asks!.page + 1) % Math.ceil(has.length / 7);
			return offer();
		}
		const no = has[asks!.page * 7 + n - 1]?.does();
		if (no) offer(no);
	}

	function begin(work: NonNullable<typeof job>, shows?: string): void {
		asks = own.talk = null;
		job = work;
		blots = [];
		if (!work.trace && drawn) {
			drawn = '';
			written(data, null, []);
			page.needsUpdate = true;
		}
		tool.geometry = work.trace ? quill : rod;
		if (shows) {
			piece.geometry.dispose();
			piece.geometry = GEAR[shows as Ref]();
			let e = extents.get(shows);
			if (!e) {
				piece.geometry.computeBoundingBox();
				const { min, max } = piece.geometry.boundingBox!;
				extents.set(shows, (e = { half: Math.max(max.x - min.x, max.z - min.z) / 2, middle: min.clone().add(max).multiplyScalar(0.5) }));
			}
			// It lies as it would on a floor, seen from over it.
			const k = 0.85 / e.half;
			piece.scale.setScalar(k);
			piece.rotation.x = Math.PI / 2;
			piece.position.set(-e.middle.x * k, e.middle.z * k, 0.12);
			// A shaft is seen from near, its head about the socket.
			if (work.wake) {
				piece.scale.setScalar(k * 3.2);
				piece.position.set(e.half * k * 2.5, 0, 0.02);
			}
		}
		if (work.hold) light.geometry = glows[LIGHTS[work.hold.sigil] ?? 'diamond'];
		if (work.wake) light.geometry = glows[WOKEN[work.a.ref] ?? 'crystal'];
		bench.lifts = work.trace ? 0.004 : 0.075;
		bench.begin({ at: middle.clone(), out, up, half: HALF, ahead: 0.3, over: 0.4 }, scene);
	}

	function ends(): void {
		job = null;
		bench.leave();
	}

	function draws(dt: number, holds: boolean): void {
		const { a, trace } = job!;
		trace!.step(dt);
		const at = bench.sees();
		const did = trace!.pen(at, holds && bench.ready);
		bench.lifts = trace!.down ? 0.001 : 0.012;
		if (did === 'strays' || did === 'lifts' || did === 'wrong') {
			if (at) blots.push(at);
			me.pitch -= 0.004;
			pack.news.push(words(trace!.spoilt ? 'news.rune_spoilt' : did === 'strays' ? 'news.rune_strays' : did === 'lifts' ? 'news.rune_lifts' : 'news.rune_wrong'));
		}
		if (trace!.spoilt) {
			spends(pack, a);
			return ends();
		}
		if (!trace!.finished) return;
		if (spends(pack, a)) {
			const { spotless } = trace!;
			pays(game, 'enchanting', a, spotless);
			sparks.floor = middle.y - 0.2;
			sparks.burst(middle, UP, 14, inkAt('azure'), 0.25);
			if (spotless) pack.news.push(words('news.craft_spotless'));
		}
		ends();
	}

	function binding(dt: number, holds: boolean): void {
		const { a, hold } = job!;
		const { sigil, work } = hold!;
		work.step(dt, holds && bench.ready ? bench.sees(3) : null);
		if (!work.finished) return;
		const on = pack.worn.by_slot[boundOn(sigil)];
		if (on && !sigilOf(on) && spends(pack, a)) {
			const took = Math.random() < takes(a, work.held, work.spotless);
			if (took) pack.marks(boundOn(sigil), sigil);
			else on.wear = Math.min(Math.max(on.wear, life(on.item_ref) - 1), on.wear + Math.ceil(life(on.item_ref) * SCORCHES));
			crafts(a, () => learns(game, 'enchanting', took ? teaches(a, level(), work.spotless) : a.xp_reward / 2));
			pack.news.push(words(took ? 'news.sigil_takes' : 'news.sigil_burns', { item: nameFor(on.item_ref), sigil: nameFor(sigil) }));
			if (took && work.spotless) pack.news.push(words('news.craft_spotless'));
			sparks.floor = middle.y - 0.2;
			sparks.burst(middle, UP, took ? 16 : 8, inkAt(took ? (LIGHTS[sigil] ?? 'diamond') : 'dark'), 0.25);
			dress(game);
		}
		ends();
	}

	function reading(dt: number, strikes: boolean, turns: boolean): void {
		const { a, read } = job!;
		const { laid, work } = read!;
		if (bench.ready || !work.shows) work.step(dt);
		if (turns && !work.shows) {
			work.again();
			work.flaws++;
		}
		const at = bench.sees();
		const hit = strikes && at ? work.strike(...at) : null;
		if (hit !== null) {
			bench.goes([{ long: 0.05, to: () => bench.aims(at!, 0.01) }]);
			sparks.floor = middle.y - 0.2;
			sparks.burst(bench.place(...at!, 0.05), UP, hit ? 5 : 2, inkAt(hit ? 'gold' : 'steel'), 0.2);
			if (!hit) pack.news.push(words(work.spoilt ? 'news.break_spoilt' : 'news.break_wrong'));
		}
		if (!work.finished && !work.spoilt) return;
		const there = pack.grid.placed.includes(laid);
		if (there && spends(pack, a)) {
			const { item } = laid;
			if (work.spoilt) item.wear = Math.min(Math.max(item.wear, life(item.item_ref) - 1), item.wear + Math.ceil(life(item.item_ref) * SCORCHES));
			else {
				pack.scrap(laid);
				pays(game, 'enchanting', a, work.spotless);
				if (work.spotless) pack.news.push(words('news.craft_spotless'));
				sparks.burst(middle, UP, 14, inkAt('ash'), 0.3);
			}
		}
		ends();
	}

	function waking(dt: number, strikes: boolean): void {
		const { a } = job!;
		const wake = job!.wake!;
		const how = strikes && bench.ready ? wake.strike() : bench.ready ? wake.step(dt) : null;
		if (how) {
			if (strikes) bench.goes([{ long: 0.05, to: () => bench.aims([0, 0], 0.02) }]);
			sparks.floor = middle.y - 0.2;
			if (how === 'catches') sparks.burst(middle, UP, 6, inkAt(WOKEN[a.ref] ?? 'crystal'), 0.25);
			else pack.news.push(words(wake.spoiled ? 'news.wake_spoilt' : how === 'early' ? 'news.wake_early' : 'news.wake_late'));
		}
		if (!wake.finished && !wake.spoiled) return;
		// A crystal that would not wake is ash, but what it was to be set in is none the worse.
		if (wake.spoiled) {
			if (pack.count('rune-ash')) pack.take('rune-ash');
		} else if (spends(pack, a)) {
			pays(game, 'enchanting', a, wake.spotless);
			sparks.burst(middle, UP, 18, inkAt(WOKEN[a.ref] ?? 'crystal'), 0.35);
			pack.news.push(words('news.wakes', { item: nameFor(a.outputs![0].item_ref) }));
			if (wake.spotless) pack.news.push(words('news.craft_spotless'));
		}
		ends();
	}

	function show(): void {
		const { hold, read, trace, wake } = job ?? {};
		piece.visible = !!(hold || read || wake);
		light.visible = ring.visible = !!(hold || wake);
		socket.visible = !!wake;
		if (wake) {
			light.position.set(0, 0, 0.03);
			light.rotation.z += 0.02 + 0.08 * wake.done;
			light.scale.setScalar(0.9 + 0.5 * wake.done);
			bright.uniforms.uGlow.value = 0.4 + 1.2 * wake.done;
			ring.scale.setScalar(wake.ring);
			(ring.material as ShaderMaterial).uniforms.uGlow.value = Math.abs(wake.ring - SOCKET) <= wake.near ? 1.6 : 0.5;
		}
		if (hold) {
			const { at, done, mark } = hold.work;
			const on = Math.hypot(...at) <= mark;
			light.position.set(at[0], at[1], 0.03);
			light.rotation.z += 0.06;
			light.scale.setScalar(1 - 0.35 * done);
			bright.uniforms.uGlow.value = on ? 1.6 : 0.8;
			ring.scale.setScalar(mark);
			(ring.material as ShaderMaterial).uniforms.uGlow.value = on ? 1.3 : 0.4;
		}
		marks.forEach((m, k) => {
			const at = read?.work.marks[k];
			m.visible = !!at;
			if (!at) return;
			m.position.set(at[0], at[1], 0.03);
			const { lit: now, order, struck } = read!.work;
			const on = now === k || order.indexOf(k) < struck;
			m.material = on ? lit : dull;
			m.scale.setScalar(now === k ? 1.45 : 1);
		});
		const looks = trace ? `${trace.stroke} ${Math.round(trace.at * 50)} ${Math.round(trace.shown * 12)} ${trace.down} ${blots.length}` : '';
		// What was written stays on the page until something else is.
		if (looks === drawn || !trace) return;
		drawn = looks;
		written(data, trace, blots);
		page.needsUpdate = true;
	}

	return (dt) => {
		const { answers, asks: pressed, holds, strikes, turns } = asked(own);
		sparks.update(dt, camera.position);
		stand.visible = Math.hypot(stand.position.x - feet.x, stand.position.z - feet.z) < SEEN && walled(STANDS.house);
		const near = !job && !bench.out && calm(game) && before();
		if (asks) {
			if (pressed || !near || !free(game)) asks = own.talk = null;
			else if (answers) choose(answers);
		} else if (pressed && near && free(game)) {
			asks = { mode: null, page: 0 };
			offer();
		} else if (pressed && job) ends();
		if (job && !bench.leaving) {
			if (job.trace) {
				if (turns) job.trace.again();
				draws(dt, holds);
			} else if (job.hold) binding(dt, holds);
			else if (job.wake) waking(dt, strikes);
			else reading(dt, strikes, turns);
		}
		show();
		bench.step(dt);
		if (bench.leaving) job = null;
		own.at = near;
		own.out = bench.out;
		const { hold, read, trace, wake } = job ?? {};
		own.gauge = wake
			? { low: true, heat: 0, band: null, done: wake.done, flaws: wake.flaws }
			: trace
			? { low: true, heat: 0, band: { low: 0, high: 0 }, done: trace.done, flaws: Math.min(BLOTS, trace.blots) }
			: hold
				? { low: true, heat: Math.max(0, 1 - Math.hypot(...hold.work.at) / (hold.work.mark * 2)), band: { low: 0.5, high: 1 }, done: hold.work.done, flaws: Math.min(3, hold.work.slips), shades: ['#5a4a6a', '#c8a8f0', '#c8a8f0'] }
				: read
					? { low: true, heat: 0, band: { low: 0, high: 0 }, done: read.work.struck / read.work.order.length, flaws: Math.min(SPOILS, read.work.flaws) }
					: null;
		const stops: [string, string] = ['E', words('prompts.craft_leave')];
		own.says = wake
			? [[words('keys.click'), words('prompts.wake_strike')], stops]
			: trace
			? [[words('keys.click'), words('prompts.rune_draw')], ...(trace.shown < 0.9 ? [['R', words('prompts.rune_look')] as [string, string]] : []), stops]
			: hold
				? [[words('keys.click'), words('prompts.sigil_hold')], stops]
				: read
					? [[words('keys.click'), words('prompts.break_strike')], ['R', words('prompts.rune_look')], stops]
					: near
						? [['E', words('prompts.lectern')]]
						: [];
	};
}
