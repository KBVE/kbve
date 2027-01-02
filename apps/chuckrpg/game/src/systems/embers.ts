import { Mesh, Vector3 } from 'three';
import type { Brand, Glow } from '../brands';
import { TALL, WIDE, type Fern } from '../ferns';
import { part } from '../figures';
import { fire, flame } from '../fire';
import { Struck, bodies, targets, type Game, type System } from '../game';
import { BURNS } from '../psx';
import type { Target } from '../target';
import type { Blaze } from '../wary';

/** How near a flame must be to a fern's root to light it: a torch's, a burning body's, and another fern's, in metres. */
const CATCHES = { torch: 0.5, body: 0.45, fern: 0.75 };
/** How high over the floor a flame still lights what grows there, in metres, and how far a fern has burnt when it lights the next. */
const LOW = 0.6;
const SPREADS = 0.2;
/** While it has burnt between these shares it hurts whoever is in it, once so often, in seconds. */
const HOT = [0.04, 0.8];
const AGAIN = 1;
/** What that does: to the player in health, and to others the same, of the 4 that a sword's blow is worth. */
const HARM = 1;
const BLOW = 4;
const JOLT = 0.02;
/** How large its flame is, and how much light it gives beside a torch. */
const FLAME = 0.95;
const LIGHT = 0.75;
/** Half how wide it leaves the floor black, the wall behind it, under a torch, and under one who burns where they lie, in metres. */
const BLACK = { floor: 0.5, wall: 0.4, torch: 0.2, body: 0.4 };
/** How far from a limb fire blackens skin, at first and at most, in metres, and how much further each time it bites. */
const SEARS = { from: 0.03, most: 0.06, more: 0.01 };
/** The same from where a hot blade or a torch met it. */
const BRANDS = { from: 0.035, most: 0.06, more: 0.005 };

interface Fire {
	fern: Fern;
	mesh: Mesh;
	glow: Glow;
	wall: boolean;
	blaze: Blaze;
}

const DOWN = new Vector3(0, -1, 0);

/** What fire does to what it touches: ferns burn away and hurt whoever walks through them, and floors, walls and bodies are charred. */
export function embers(game: Game): System {
	const { brands, burning, chambers, feet, ground, life, soot, stage } = game;
	const { ferns } = chambers;
	const { world, renderer } = stage;
	const [shape, look] = [flame(), fire()];
	const fires: Fire[] = [];
	/** How long until each can be hurt by a fern again. */
	const spared = new Map<Target | 'player', number>();
	/** Where each torch has last blackened the floor. */
	const lay = new WeakMap<Brand, Vector3>();
	const charred = new WeakSet<Target>();

	const askew = (normal: Vector3) => new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).sub(normal);
	function blacken(from: Vector3, way: Vector3, far: number, size: number): void {
		const face = ground.struck(from, from.clone().addScaledVector(way, far));
		if (face) soot.add(face, askew(face.normal), size);
	}

	function light(fern: Fern): void {
		if (!ferns.light(fern)) return;
		const mesh = new Mesh(shape, look);
		mesh.position.copy(fern.at);
		mesh.scale.setScalar(1e-3);
		mesh.frustumCulled = false;
		world.add(mesh);
		fires.push({ fern, mesh, glow: { at: fern.at.clone().setY(0.45), lit: 0, yields: true }, wall: false, blaze: { at: fern.at, out: { x: -Math.sin(fern.turn), z: -Math.cos(fern.turn) } } });
		blacken(fern.at.clone().setY(0.3), DOWN, 0.6, BLACK.floor);
	}

	burning.sears = (of, limb, bites, sear) => {
		const { a, b, r } = limb.follow();
		const { from, most, more } = sear ? BRANDS : SEARS;
		const reach = Math.min(most, from + bites * more);
		of.blood.char(renderer, part(of.figure, 'body'), sear ? { ...sear, reach } : { a, b, reach: r * 0.4 + reach });
		if (game.outside || !of.fallen || charred.has(of) || Math.min(a.y, b.y) > 0.4) return;
		charred.add(of);
		blacken(a.clone().lerp(b, 0.5), DOWN, 1, BLACK.body);
	};

	function spread(): void {
		for (const { at, normal, r } of game.blasts.splice(0)) {
			for (const f of ferns.near(at, r)) light(f);
			blacken(at, normal.clone().negate(), 0.8, BLACK.floor);
		}
		for (const b of brands.all) {
			if (!b.body) continue;
			const { at } = b.body.points[0];
			if (at.y > LOW) continue;
			for (const f of ferns.near(at, CATCHES.torch)) light(f);
			if (!b.rests || (lay.get(b)?.distanceTo(at) ?? Infinity) < 0.2) continue;
			lay.set(b, at.clone());
			blacken(at.clone().setY(at.y + 0.1), DOWN, 0.5, BLACK.torch);
		}
		// The dungeon's ferns are not out in the valley, though they may have the same places there.
		if (!game.outside) for (const { limb } of burning.all.values()) {
			const low = limb.a.y < limb.b.y ? limb.a : limb.b;
			// What stands in one has its feet there, wherever it burns.
			if (low.y < 1.3) for (const f of ferns.near(low, CATCHES.body)) light(f);
		}
		for (const { fern } of [...fires]) if (ferns.burnt(fern) > SPREADS) for (const f of ferns.near(fern.at, CATCHES.fern)) light(f);
	}

	/** Hurts whoever is in one that burns. */
	function scorch({ at }: Fern): void {
		const off = (p: { x: number; z: number }) => Math.hypot(p.x - at.x, p.z - at.z);
		if (!spared.has('player') && off(feet) < WIDE && feet.y < TALL && life.hurt(HARM)) {
			spared.set('player', AGAIN);
			game.jolt.x = JOLT;
		}
		for (const e of new Set([...bodies(game), ...targets(game)])) {
			const of = Struck[e];
			if (of.fallen || spared.has(of) || off(of.at) > WIDE + of.size * 2) continue;
			const limb = of.limbs.find((l) => l.health > 0 && l.follow() && Math.min(l.a.y, l.b.y) < TALL && Math.min(off(l.a), off(l.b)) < WIDE);
			if (!limb) continue;
			spared.set(of, AGAIN);
			of.cut(limb, HARM / BLOW, new Vector3());
			burning.sears?.(of, limb, 1, null);
		}
	}

	return (dt) => {
		if (dt) {
			for (const [of, left] of spared) if (left > dt) spared.set(of, left - dt);
			else spared.delete(of);
			spread();
		}
		for (const one of [...fires]) {
			const { fern, mesh, glow } = one;
			const far = ferns.burnt(fern);
			if (far >= 1) {
				mesh.removeFromParent();
				glow.lit = 0;
				fires.splice(fires.indexOf(one), 1);
				continue;
			}
			// It flares up as the fronds catch, and is low by the time there is only the stem.
			const much = Math.min(1, (far * BURNS) / 0.8) * (1 - Math.max(0, far - 0.45) / 0.55) ** 0.8;
			mesh.scale.setScalar(Math.max(1e-3, FLAME * much));
			glow.lit = much * LIGHT;
			game.fires.push(glow);
			if (!one.wall && far > 0.15) {
				one.wall = true;
				blacken(fern.at.clone().setY(0.4), new Vector3(Math.sin(fern.turn), 0, Math.cos(fern.turn)), 0.6, BLACK.wall);
			}
			if (dt && far > HOT[0] && far < HOT[1]) scorch(fern);
		}
		game.blazes = fires.filter(({ fern }) => ferns.burnt(fern) < HOT[1]).map(({ blaze }) => blaze);
	};
}
