import { BufferGeometry, Float32BufferAttribute, Mesh } from 'three';
import type { Spot } from '../dungeon';
import { Enemy, bodies, type Game, type System } from '../game';
import { WELL } from '../joinery';
import { STANDS } from '../water';

/** How far someone goes between two steps that are seen on water, in metres, and how far to the side of them each foot is. */
const STEP = 0.6;
const FOOT = 0.12;
/** How often a drop falls from the rock near the player, in seconds, and how near. */
const DRIPS = 0.12;
const ABOUT = 11;
/** How many of those times one falls into a well there. */
const DROPS = 0.12;

/** Rings round whoever wades, and where the rock drips. */
export function water(game: Game): System {
	const { chambers, feet, later, stage, warren } = game;
	const { rings, wet } = chambers;
	const last = new Map<number, Spot & { left: boolean }>();
	let due = 0;

	// Compiled before any is come to.
	const speck = new BufferGeometry().setAttribute('position', new Float32BufferAttribute(new Array(9).fill(0), 3)).setAttribute('aDeep', new Float32BufferAttribute([0, 0, 0], 1));
	const early = new Mesh(speck, wet);
	early.frustumCulled = early.visible = false;
	stage.world.add(early);
	later.push(early);

	function wades(who: number, { x, y, z }: { x: number; y: number; z: number }, now: number): void {
		const was = last.get(who);
		if (warren.wade({ x, z }) <= 0 || y > -STANDS) return void last.delete(who);
		if (!was) {
			rings.add({ x, z }, now, 1);
			return void last.set(who, { x, z, left: false });
		}
		const [dx, dz] = [x - was.x, z - was.z];
		const far = Math.hypot(dx, dz);
		if (far < STEP) return;
		const side = was.left ? FOOT : -FOOT;
		rings.add({ x: x - (dz / far) * side, z: z + (dx / far) * side }, now, 0.8);
		last.set(who, { x, z, left: !was.left });
	}

	return (dt, now) => {
		wades(-1, feet, now);
		for (const e of bodies(game)) if (!Enemy[e].fallen) wades(e, Enemy[e].at, now);
		due -= dt;
		if (due > 0) return;
		due = DRIPS * (0.5 + Math.random());
		const [a, far] = [Math.random() * Math.PI * 2, Math.sqrt(Math.random()) * ABOUT];
		const at = { x: feet.x + Math.cos(a) * far, z: feet.z + Math.sin(a) * far };
		if (warren.wade(at) > 0) rings.add(at, now, 0.45);
		if (Math.random() > DROPS) return;
		const wells = warren.props(feet, ABOUT).filter((p) => p.kind === 'well');
		const well = wells[Math.floor(Math.random() * wells.length)];
		if (well) rings.add({ x: well.x + Math.cos(a) * WELL.inner * 0.6, z: well.z + Math.sin(a) * WELL.inner * 0.6 }, now, 0.5);
	};
}
