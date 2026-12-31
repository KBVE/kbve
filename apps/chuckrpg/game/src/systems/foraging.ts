import { Matrix4, Mesh, Object3D, Quaternion, Vector3, type BufferGeometry, type Scene } from 'three';
import { PICK, claim } from '../claims';
import { asked, calm, ease, free, pays, trade } from '../craft';
import { KINDS, SPOT, bare, bloom, spotOf, type Bed } from '../flowers';
import { treads } from '../flora';
import { CLEAR, Gone, PATCHES, Pinch, aimed, band, forage, gets, heldBy, stray, type Band, type Pick, type Wild } from '../foraging';
import type { Game, System } from '../game';
import { GEAR, inks } from '../gear';
import { nameFor, type Ref } from '../pack';
import { surface } from '../psx';
import { casts } from '../shadow';
import { Shards } from '../shards';
import { growth } from '../sources';
import { Busy, Reacher, Stance } from '../stance';
import { takes } from '../tally';
import { ground } from '../valley';
import { DYED, WILDS, dyeAt, dyes, merged, verdure, type Dye, type Grown } from '../wild';
import { words } from '../words';

/** How near a plant has to be to get down to, how far off its edge a look at it still is, and how far the player can shift before they are up again, in metres. */
const REACH = 1.7;
const ABOUT = 0.16;
const LEAVES = 1.7;
/** How far off plants are drawn and how near they do not come up again, in metres. */
const SEEN = 48;
const BY = 20;
/** Where a stem is brought to before the eye, and the most the player leans and gets down for it, in metres. */
const SPARE = { ahead: 0.46, down: 0.24 };
const MOST = { leans: 0.55, sinks: 1.27 };
/** How low a look has to be for it to be at the valley's own flowers, in radians, how far up its stem one is held, and how near a look has to come to that, in metres. */
const LOW = -0.35;
const HELD = 0.42;
const SLIM = 0.055;
/** How long what was picked takes to the hand and what was crushed to the ground, in seconds, and how many can be on their way. */
const FLIES = 0.45;
const FALLS = 0.7;
const PIECES = 5;
/** From how much ease on a plant is known from what only looks like it. */
const KNOWS = 0.3;
/** How much of the band is so near its middle that the stem is not marked at all. */
const NEAT = 0.6;
const FOLLOWS = 13;

/** Which are not what they seem, and what they seem to be. */
const FALSE: Partial<Record<Wild, 'porcini' | 'chanterelle' | 'mushroom'>> = { bolete: 'porcini', jack: 'chanterelle', deathcap: 'mushroom' };
/** What each of those is called once it is known, what is said of one that was picked, and how it is told from the real one. */
const SAID = {
	bolete: ['prompts.forage_bolete', 'news.forage_bolete', 'prompts.forage_tell_bolete'],
	jack: ['prompts.forage_jack', 'news.forage_jack', 'prompts.forage_tell_jack'],
	deathcap: ['prompts.forage_deathcap', 'news.forage_deathcap', 'prompts.forage_tell_deathcap'],
} as const;
const twinned = (kind: Wild | null): kind is keyof typeof SAID => kind !== null && kind in SAID;
/** What flies off each as it is picked. */
const DUST: Partial<Record<Pick, Dye>> = { 'gather-rose': 'red', 'gather-sunflower': 'gold', 'gather-buttercup': 'gold', 'gather-lavender': 'mauve', 'gather-berry': 'berry', 'gather-porcini': 'brown', 'gather-chanterelle': 'yolk', 'gather-fly-agaric': 'white', 'gather-mushroom': 'cream' };

interface Held {
	id: string;
	act: Pick | null;
	kind: Wild | null;
	at: Vector3;
	r: number;
	/** What comes away, and where that stands; one of the valley's own has none. */
	piece: BufferGeometry | null;
	lies: Matrix4;
	patch: number;
}

const UP = new Vector3(0, 1, 0);

/** What grows wild: where it stands, the picking of it by the stem, and its coming up again. `tick` is for wherever else the player is. */
export function foraging(game: Game, scene: Scene, bed: () => Bed | null): { run: System; tick: System } {
	const { feet, hands, me, pack, skills, stage } = game;
	const { camera } = stage;
	const t = trade();
	game.trades.push(t);
	const gone = new Gone(game.resumes?.outside?.foraged);
	game.keeps.push((save) => void (save.outside!.foraged = gone.kept));
	for (const id of gone.all) if (id[0] === 's') bare.spots.add(id.slice(1));
	for (const p of PATCHES)
		for (const [, x, z] of p.plants)
			for (let i = -2; i <= 2; i++)
				for (let j = -2; j <= 2; j++) if (Math.hypot(i, j) * SPOT < CLEAR) bare.spots.add(spotOf(Math.floor((p.x + x) / SPOT) + i, Math.floor((p.z + z) / SPOT) + j));
	bare.changes++;

	const stuff = verdure();
	const shapes = new Map<Wild, Grown>();
	const shape = (kind: Wild) => shapes.get(kind) ?? shapes.set(kind, WILDS[kind]()).get(kind)!;
	const holds = new Map<string, Held>();
	const patches = PATCHES.map((p, n) => {
		const bodies: BufferGeometry[] = [];
		const own: Held[] = [];
		p.plants.forEach(([kind, x, z, turn, size], i) => {
			const foot = new Vector3(p.x + x, 0, p.z + z);
			foot.y = ground(foot);
			const lies = new Matrix4().compose(foot, new Quaternion().setFromAxisAngle(UP, turn), new Vector3(size, size, size));
			const { body, holds: its } = shape(kind);
			bodies.push(body.clone().applyMatrix4(lies));
			its.forEach((h, k) => {
				const held = { id: heldBy(p, i, k), act: h.act, kind, at: h.at.clone().applyMatrix4(lies), r: h.r * size, piece: h.piece, lies, patch: n };
				own.push(held);
				holds.set(held.id, held);
			});
		});
		const mesh = casts(new Mesh(undefined, stuff));
		scene.add(mesh);
		return { x: p.x, z: p.z, body: merged(bodies), holds: own, mesh, stale: true };
	});
	const loose = Array.from({ length: PIECES }, () => {
		const mesh = new Mesh(shape('buttercup').body, stuff);
		mesh.matrixAutoUpdate = false;
		mesh.visible = false;
		scene.add(mesh);
		return { mesh, h: null as Held | null, left: 0, long: 1, falls: false, own: false };
	});
	let next = 0;
	const item = surface({ map: inks(), smooth: true });
	const bits = new Shards(dyes(), DYED);
	scene.add(bits.mesh);
	game.later.push(bits.mesh, ...loose.map((l) => l.mesh));

	/** What is being picked at, the pinch on it if there is one, and which have been marked by one that slipped. */
	let job: { at: Vector3; patch: number | null } | null = null;
	let pinch: { h: Held; p: Pinch; mesh: Mesh | null } | null = null;
	const marked = new Set<string>();
	/** How far a stem that was let go of too soon still sways, in radians. */
	let sways = 0;
	const stance = new Stance(game);
	/** Where the hand is before the eye, and how closed. */
	const hand = { at: new Vector3(0.17, -0.22, -0.36), curl: 0.3 };
	/** Between the finger and the thumb. */
	const tips = new Object3D();
	tips.position.set(-0.012, 0.03, -0.062);
	hands.right.grip.add(tips);
	const reacher = new Reacher(hands.right, game.own);
	const busy = new Busy(game, () => reacher.fit(tips, hand.at, hand.at.clone().add(side.set(0.05, -0.03, 0.12)), (at) => hands.right.aim({ at: [at.x, at.y, at.z], point: [-0.42, 0.12, -0.9], palm: [-0.86, -0.3, 0.38], curl: hand.curl }), 4));

	const look = new Vector3();
	const spot = new Vector3();
	const side = new Vector3();
	const [turned, off, back] = [new Matrix4(), new Matrix4(), new Matrix4()];
	const tilt = new Quaternion();

	function rebuild(n: number): void {
		const p = patches[n];
		p.stale = false;
		p.mesh.geometry.dispose();
		p.mesh.geometry = merged([p.body, ...p.holds.filter((h) => !gone.has(h.id) && pinch?.h !== h).map((h) => h.piece!.clone().applyMatrix4(h.lies))]);
	}
	const changed = (h: Held) => {
		if (h.patch >= 0) rebuild(h.patch);
	};

	let own: { cell: string; all: Held[] } = { cell: '', all: [] };
	/** The valley's own flowers about the player. */
	function strays(): Held[] {
		const b = bed();
		if (!b) return [];
		const [cx, cz] = [Math.floor(feet.x / b.each), Math.floor(feet.z / b.each)];
		const cell = `${cx},${cz},${b.near.x},${b.near.z},${bare.changes}`;
		if (own.cell === cell) return own.all;
		const all: Held[] = [];
		const n = Math.ceil((REACH + 0.2) / b.each);
		for (let i = -n; i <= n; i++)
			for (let j = -n; j <= n; j++) {
				const f = bloom(b, cx + i, cz + j);
				const act = f && stray(f.kind);
				if (!f || !act) continue;
				const high = (KINDS[f.kind].card[1] / 1000) * f.size;
				all.push({ id: `s${spotOf(cx + i, cz + j)}`, act, kind: null, at: new Vector3(f.x, ground({ x: f.x, z: f.z }) + high * HELD, f.z), r: SLIM, piece: null, lies: new Matrix4(), patch: -1 });
			}
		own = { cell, all };
		return all;
	}

	const there = (h: Held) => Math.hypot(h.at.x - feet.x, h.at.z - feet.z);
	/** What can be picked from here, and of what patch. */
	function within(): Held[] {
		if (job) return (job.patch === null ? strays() : patches[job.patch].holds).filter((h) => !gone.has(h.id));
		const near = patches.filter((p) => Math.hypot(p.x - feet.x, p.z - feet.z) < REACH + 2.2).flatMap((p) => p.holds.filter((h) => !gone.has(h.id) && there(h) < REACH));
		return me.pitch < LOW ? [...near, ...strays().filter((h) => there(h) < REACH)] : near;
	}

	const level = () => skills.level('foraging');
	/** Whether it is known for what it is. */
	const known = (h: Held) => !h.kind || !(h.kind in FALSE || ['porcini', 'chanterelle', 'mushroom'].includes(h.kind)) || ease(forage(`gather-${FALSE[h.kind] ?? h.kind}` as Pick), level()) >= KNOWS;
	const called = (h: Held): string => {
		if (!known(h)) return words('prompts.forage_some_mushroom');
		if (h.act) return nameFor(gets(h.act));
		return words(twinned(h.kind) ? SAID[h.kind][0] : 'prompts.forage_unripe');
	};

	function begin(h: Held): void {
		if (h.act && level() < forage(h.act).required_level) return void pack.news.push(words('news.forage_low', { level: forage(h.act).required_level }));
		job = { at: h.at.clone(), patch: h.patch >= 0 ? h.patch : null };
		stance.over(h.at, SPARE, MOST);
		busy.begin();
	}

	function leave(): void {
		if (!job) return;
		if (pinch) lets();
		job = null;
		stance.up();
		busy.leave();
	}

	/** Has a stem spring back. */
	function lets(): void {
		const { h, mesh } = pinch!;
		if (mesh) mesh.visible = false;
		pinch = null;
		changed(h);
	}

	/** Something comes away, to the hand or to the ground. */
	function comes(h: Held, falls: boolean, as?: Ref): void {
		const l = loose[next++ % PIECES];
		if (l.own) l.mesh.geometry.dispose();
		l.own = !h.piece;
		l.mesh.geometry = h.piece ?? GEAR[as!]().rotateZ(Math.PI / 2);
		l.mesh.material = h.piece ? stuff : item;
		Object.assign(l, { h, falls, left: falls ? FALLS : FLIES, long: falls ? FALLS : FLIES });
		if (!h.piece) h.lies.makeTranslation(h.at);
	}

	function ends(end: 'comes' | 'slips' | 'crushed'): void {
		const { h, p, mesh } = pinch!;
		const { grip, band: b } = p;
		if (mesh) mesh.visible = false;
		pinch = null;
		if (end === 'slips') {
			sways = 0.22;
			marked.add(h.id);
			pack.news.push(words('news.forage_slips'));
			return changed(h);
		}
		waits.add(h.id);
		changed(h);
		claim(game, PICK + h.id, (made) => {
			waits.delete(h.id);
			if (made) has(h, end === 'crushed', grip, b);
		});
	}

	/** One is the player's: it comes away, and is gone from where it grew. */
	function has(h: Held, crushed: boolean, grip: number, b: Band): void {
		gone.take(h.id);
		if (h.patch < 0) {
			bare.spots.add(h.id.slice(1));
			bare.changes++;
		} else changed(h);
		const a = forage(h.act ?? 'gather-mushroom');
		bits.floor = h.at.y - 0.08;
		bits.burst(h.at, UP, !crushed ? 4 : 9, dyeAt((h.act && DUST[h.act]) ?? 'leaf'), 0.16);
		comes(h, crushed || !h.act, gets(a.ref as Pick));
		if (crushed) pack.news.push(words('news.forage_crushed'));
		else if (!h.act) pack.news.push(words(twinned(h.kind) ? SAID[h.kind][1] : 'news.forage_unripe'));
		else {
			const neat = !marked.has(h.id) && Math.abs(grip - (b.low + b.high) / 2) < ((b.high - b.low) / 2) * NEAT;
			if (neat) pack.news.push(words('news.forage_neat'));
			takes(h.patch < 0 ? null : growth(`pick ${h.id}`), () => pays(game, 'foraging', a, neat), a.ref);
		}
		marked.delete(h.id);
		if (job && !pinch && !within().some((o) => o.act && there(o) < REACH)) leave();
	}

	/** Those the player has asked the zone for. */
	const waits = new Set<string>();
	/** Whether flowers were heard of that are not yet seen to be gone, and when the last were. */
	const late = { any: false, at: -Infinity };
	/** Has what others picked be gone here too. */
	function hear(now: number): void {
		let mine = false;
		game.picked?.take().forEach((left, id) => {
			const h = holds.get(id);
			if ((!h && !/^s-?\d+,-?\d+$/.test(id)) || !gone.told(id, left, now)) return;
			mine ||= !!job && (h ? h.patch === job.patch : job.patch === null);
			if (pinch?.h.id === id) {
				pack.news.push(words('news.forage_taken'));
				lets();
			}
			if (h) patches[h.patch].stale = true;
			else {
				bare.spots.add(id.slice(1));
				late.any = true;
			}
		});
		// Each change has all that grows looked through again.
		if (late.any && now - late.at > 1) {
			[late.any, late.at] = [false, now];
			bare.changes++;
		}
		if (mine && !pinch && !within().some((o) => o.act && there(o) < REACH)) leave();
	}

	function regrow(dt: number, now: number, by: (id: string) => boolean): void {
		const back = gone.grow(dt, now, by);
		if (!back.length) return;
		for (const id of back) {
			const h = holds.get(id);
			if (h) patches[h.patch].stale = true;
			else if (bare.spots.delete(id.slice(1))) bare.changes++;
		}
	}
	const near = (id: string): boolean => {
		const h = holds.get(id);
		const [x, z] = h ? [h.at.x, h.at.z] : id.slice(1).split(',').map((v) => Number(v) * SPOT);
		return Math.hypot(x - feet.x, z - feet.z) < BY;
	};

	return {
		tick: (dt, now) => regrow(dt, now, () => false),
		run(dt, now) {
			const { asks, holds: held, strikes } = asked(t);
			hear(now);
			regrow(dt, now, near);
			for (const [n, p] of patches.entries()) {
				p.mesh.visible = Math.hypot(p.x - feet.x, p.z - feet.z) < SEEN;
				if (p.mesh.visible && p.stale) rebuild(n);
			}
			bits.update(dt, camera.position);
			camera.getWorldDirection(look);
			const idle = !job && !busy.on && free(game);
			const all = job || idle ? within() : [];
			// Standing, a look at any of a plant is at it; down by it, only one at its stem.
			const i = all.length ? aimed(camera.position, look, job ? all : all.map((h) => ({ at: h.at, r: h.r + ABOUT })), job ? 1.5 : 2.6) : null;
			const on = i === null ? null : all[i];
			t.at = idle && on !== null;
			if (job) {
				if (asks || !calm(game) || Math.hypot(job.at.x - feet.x, job.at.z - feet.z) > LEAVES) leave();
				else if (strikes && busy.ready && !pinch && on && !waits.has(on.id)) {
					const a = forage(on.act ?? (`gather-${(on.kind && FALSE[on.kind]) ?? { bush: 'berry', pear: 'prickly-pear', pitaya: 'dragonfruit' }[on.kind as string]}` as Pick));
					if (level() < a.required_level) pack.news.push(words('news.forage_low', { level: a.required_level }));
					else {
						const mesh = on.piece ? loose[next++ % PIECES] : null;
						if (mesh) Object.assign(mesh, { h: null, left: 0 });
						if (mesh?.own) mesh.mesh.geometry.dispose();
						if (mesh) [mesh.own, mesh.mesh.geometry, mesh.mesh.material] = [false, on.piece!, stuff];
						pinch = { h: on, p: new Pinch(a, level()), mesh: mesh?.mesh ?? null };
						changed(on);
						if (there(on) > SPARE.ahead + 0.5) stance.over(on.at, SPARE, MOST);
					}
				} else if (pinch) {
					const end = pinch.p.step(dt, held, on === pinch.h || aimed(camera.position, look, [{ at: pinch.h.at, r: pinch.h.r * 1.8 }]) === 0);
					if (end) ends(end);
				}
			} else if (idle && asks && on) begin(on);

			sways *= Math.exp(-dt * 3);
			const to = pinch?.h ?? (job && on ? on : null);
			if (job || busy.on) {
				if (to) {
					camera.worldToLocal(spot.copy(to.at));
					// The fingers wait to its right and below until they close on it.
					if (!pinch) spot.add(side.set(0.045, -0.03, 0.05));
				} else spot.set(0.15, -0.2, -0.42);
				hand.at.lerp(spot, 1 - Math.exp(-dt * FOLLOWS));
				hand.curl += ((pinch ? 0.62 + pinch.p.grip * 0.38 : to ? 0.42 : 0.3) - hand.curl) * (1 - Math.exp(-dt * FOLLOWS));
			}
			if (pinch?.mesh) {
				const { h, mesh, p } = pinch;
				mesh.visible = true;
				// It trembles as it is about to be crushed.
				const over = Math.max(0, p.grip - p.band.high) * 5;
				side.set(-look.z, 0, look.x).normalize();
				tilt.setFromAxisAngle(side, -0.1 * p.grip + Math.sin(now * 42) * 0.05 * over);
				mesh.matrix.copy(off.makeTranslation(h.at)).multiply(turned.makeRotationFromQuaternion(tilt)).multiply(back.makeTranslation(-h.at.x, -h.at.y, -h.at.z)).multiply(h.lies);
				mesh.matrixWorldNeedsUpdate = true;
			}
			for (const l of loose) {
				if (!l.h) {
					if (l.mesh !== pinch?.mesh) l.mesh.visible = false;
					continue;
				}
				l.left -= dt;
				if (l.left <= 0) {
					l.mesh.visible = false;
					l.h = null;
					continue;
				}
				l.mesh.visible = true;
				const k = 1 - l.left / l.long;
				const { at, lies } = l.h;
				const size = l.falls ? 1 - k * k : 1 - 0.55 * k;
				if (l.falls) spot.copy(at).setY(at.y - 0.05 * k);
				else {
					spot.copy(look).multiplyScalar(0.3).add(camera.position).setY(camera.position.y - 0.42);
					spot.lerpVectors(at, spot, k * k);
					spot.y += Math.sin(k * Math.PI) * 0.1;
				}
				side.set(-look.z, 0, look.x).normalize();
				tilt.setFromAxisAngle(side, l.falls ? 1.4 * k : -0.5 * k);
				l.mesh.matrix.copy(off.makeTranslation(spot)).multiply(turned.makeRotationFromQuaternion(tilt)).multiply(back.makeScale(size, size, size)).multiply(off.makeTranslation(-at.x, -at.y, -at.z)).multiply(lies);
				l.mesh.matrixWorldNeedsUpdate = true;
			}
			stance.go(dt);
			treads.value += ((job ? 0 : 1) - treads.value) * (1 - Math.exp(-dt * 6));
			if (busy.on) busy.go(dt);
			t.out = job !== null || busy.on;
			t.gauge = pinch ? { heat: pinch.p.grip, band: pinch.p.band, done: 0, flaws: marked.has(pinch.h.id) ? 1 : 0 } : job && on ? { heat: 0, band: band(forage(on.act ?? 'gather-mushroom'), level()), done: 0, flaws: marked.has(on.id) ? 1 : 0 } : null;
			t.says = says(on);
		},
	};

	/** How what is here is told from what only looks like it, for one who does not know yet. */
	function tell(): [string, string][] {
		const twin = job?.patch == null ? null : patches[job.patch].holds.find((h) => twinned(h.kind) && !known(h))?.kind ?? null;
		return twinned(twin) ? [['?', words(SAID[twin][2])]] : [];
	}

	function says(on: Held | null): [string, string][] {
		if (job) return [[words('keys.click'), pinch ? words('prompts.forage_let_go') : on ? words('prompts.forage_pinch', { what: called(on) }) : words('prompts.forage_stem')], ['E', words('prompts.forage_rise')], ...tell()];
		if (!t.at || !on) return [];
		if (on.act && level() < forage(on.act).required_level) return [['E', words('prompts.forage_low', { what: called(on), level: forage(on.act).required_level })]];
		return [['E', words('prompts.forage_stem_of', { what: on.kind === 'barrel' ? words('prompts.forage_cactus') : on.kind === 'bush' ? nameFor('berry') : on.kind === 'pear' ? nameFor('prickly-pear') : on.kind === 'pitaya' ? nameFor('dragonfruit') : on.kind && on.kind in FALSE ? words('prompts.forage_some_mushroom') : called(on) })]];
	}
}
