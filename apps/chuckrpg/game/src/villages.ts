/** What is built in the valley, as its row in mapdb has it: greens, the lanes to them and the houses about them. */
import { mapdb, zonedb } from './rows';
import type PLANS from './houses.json';

const { pois, objects, extensions } = zonedb['barrow-valley'];

/** Greens the people of a village meet on, which a path goes round: the middle of each, and how far out that is. */
export const GREENS: readonly { ref: string; x: number; z: number; r: number }[] = pois.map(({ ref, position, radius }) => ({ ref, x: position.x, z: position.z, r: radius }));

/** Paths from the road to the greens, and on from them to the houses. */
export const LANES: readonly (readonly (readonly [number, number])[])[] = extensions
	.find((e) => e.key === 'paths')!
	.value.string_value.split('|')
	.map((path) => {
		const all = path.trim().split(/\s+/).map(Number);
		return Array.from({ length: all.length / 2 }, (_, i) => [all[i * 2], all[i * 2 + 1]] as const);
	});

/** Houses set down where the row says: which, the middle of all each covers, and how it is turned. */
export const PLACED: readonly { house: keyof typeof PLANS; x: number; z: number; yaw: number }[] = objects.map((o) => ({
	house: mapdb[o.object_def_ref].model_ref,
	x: o.position.x,
	z: o.position.z,
	yaw: (o.rotation_y * Math.PI) / 180,
}));
