import { Vector3 } from 'three';
import { part } from '../figures';
import { contact, type Blade } from '../foe';
import { Beast } from '../beast';
import { Enemy, Struck, edge, seen, targets, type Game, type System } from '../game';
import type { Rising } from '../heap';
import type { Heap } from '../props';
import { enlist, muster } from './foes';

/** How near the player comes before a heap stirs, in metres: out of a sword's reach. */
const STIRS = 3.4;
/** Across a great hall and more, in metres. */
const HALL = 32;
/** How far from its middle a heap is struck, and how far off the player can be, in metres. */
const GIRTH = 0.38;
const REACH = 2.6;
/** How long a blow stops the hands, in seconds. */
const STOP = 0.05;

type Where = Pick<Heap, 'id' | 'x' | 'z' | 'which' | 'turn'>;

/** The heaps there are to strike, those that are getting up too. */
function all({ feet, rising, warren }: Game): Where[] {
	const up = [...rising].map(([id, { made }]) => ({ id, x: made.foe.at.x, z: made.foe.at.z, which: 0, turn: 0 }));
	return [...warren.heaps(feet, REACH), ...up].filter((h) => Math.hypot(h.x - feet.x, h.z - feet.z) < REACH);
}

/** The heap that lies `way` from the player, no further than `far` from them. */
export function near(game: Game, way: Vector3, far: number): Where | null {
	const { feet } = game;
	const off = (h: Where) => Math.hypot(h.x - feet.x, h.z - feet.z);
	const ahead = all(game).filter((h) => off(h) - GIRTH < far && (h.x - feet.x) * way.x + (h.z - feet.z) * way.z > off(h) * 0.75 && seen(game, new Vector3(h.x, 0.35, h.z)));
	return ahead.sort((a, b) => off(a) - off(b))[0] ?? null;
}

/** Has a heap that moves wear the blood it lay in. */
function wear({ soaked }: Game, { mesh }: Rising, id: string): void {
	mesh.name = id;
	mesh.material = soaked.look(id) ?? mesh.material;
}

/** Throws a heap's bones about, struck by what goes `way`. It never gets up. */
export function smash(game: Game, h: Where, way: Vector3): void {
	const { chambers, dead, figures, rising, stage, thrown } = game;
	const up = rising.get(h.id);
	const heap = up?.heap ?? dead.raise(h.which, new Vector3(h.x, 0, h.z), h.turn, figures.body);
	if (up) {
		rising.delete(h.id);
		up.made.body.dispose();
		up.made.foe.dispose();
	} else {
		chambers.stir(h.id);
		wear(game, heap, h.id);
		stage.world.add(heap.mesh);
	}
	heap.burst(new Vector3(h.x, 0, h.z), way.clone().setY(0).normalize());
	thrown.push(heap);
}

/** Heaps of bones that get up when the player comes near, unless they are struck before they stand. */
export function heaps(game: Game): System {
	const { chambers, dead, feet, ground, hands, rising, soaked, stage, thrown, warren } = game;
	const fresh: number[] = [];
	// One that is half up lies down again.
	game.keeps.push((save) => {
		save.warren.risen = save.warren.risen.filter((id) => !rising.has(id));
	});
	const at = new Vector3();
	let before: Blade | null = null;

	return (dt) => {
		// It knows who woke it, whichever way they went.
		for (const e of fresh.splice(0)) if (Enemy[e]) Enemy[e].hits++;

		if (game.crossed) before = null;
		const now = hands.cutting ? edge(game) : null;
		if (now && before)
			for (const h of all(game)) {
				if (!contact(stage.camera.position, before, now, { x: h.x, y: 0, z: h.z }, undefined, GIRTH) || !seen(game, at.set(h.x, 0.35, h.z))) continue;
				game.stopped = STOP;
				smash(game, h, now.tip.clone().sub(before.tip).normalize().add(at.set(h.x - feet.x, 0, h.z - feet.z).normalize()));
			}
		before = now;

		const lord = targets(game).map((e) => Struck[e]).find((b) => b instanceof Beast && b.awake);
		const hall = lord && warren.halls(lord.middle, 0)[0];
		const guards = hall ? warren.heaps(lord.middle, HALL).filter((h) => h.guard && h.id.startsWith(`${hall.id},`)) : [];
		const traps = warren.heaps(feet, STIRS).filter((h) => h.trap && seen(game, at.set(h.x, 0.35, h.z)));
		for (const h of game.awake && game.life.dead === null ? [...guards, ...traps] : []) {
			chambers.stir(h.id);
			const made = muster(game, { id: h.id, kind: 'skeleton', at: { x: h.x, z: h.z }, yaw: Math.atan2(feet.x - h.x, feet.z - h.z), gone: 0 });
			made.foe.figure.visible = made.outline.visible = false;
			const heap = dead.raise(h.which, new Vector3(h.x, 0, h.z), h.turn, part(made.foe.figure, 'body'));
			wear(game, heap, h.id);
			stage.world.add(heap.mesh);
			rising.set(h.id, { made, heap });
			break;
		}
		for (const [id, { made, heap, side }] of [...rising]) {
			made.foe.face(at.set(feet.x, feet.y, feet.z));
			made.foe.update(dt, stage.camera.position);
			made.foe.figure.updateMatrixWorld(true);
			heap.update(dt);
			if (!heap.done) continue;
			made.foe.figure.visible = made.outline.visible = true;
			soaked.pass(heap.mesh.name, made.foe.blood);
			heap.dispose();
			rising.delete(id);
			const e = enlist(game, made, side);
			if (!side) fresh.push(e);
		}
		for (const heap of [...thrown]) {
			heap.fall(dt, ground);
			if (!heap.done) continue;
			soaked.forget(heap.mesh.name);
			heap.dispose();
			thrown.splice(thrown.indexOf(heap), 1);
		}
	};
}
