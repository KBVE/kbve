/** A place the title's camera is, `up` metres over the ground, and what it looks at. */
export interface View {
	x: number;
	z: number;
	up: number;
	to: { x: number; z: number; up: number };
}

/** Each drifts from `from` to `by` while looking at `to`, in turn, then it begins again. */
export const SHOTS: { from: Omit<View, 'to'>; by: Omit<View, 'to'>; to: View['to'] }[] = [
	{ from: { x: 8, z: 52, up: 2 }, by: { x: 11, z: 47, up: 2.2 }, to: { x: 22, z: 37, up: 2.6 } },
	{ from: { x: 17, z: 30, up: 1.9 }, by: { x: 18, z: 42, up: 2.1 }, to: { x: 10, z: 90, up: 3 } },
	{ from: { x: 44, z: -6, up: 9 }, by: { x: 44, z: 10, up: 10 }, to: { x: 12, z: 36, up: 1 } },
	{ from: { x: 6, z: -26, up: 2.6 }, by: { x: 9, z: -38, up: 2.4 }, to: { x: 23, z: -37, up: 2 } },
	{ from: { x: 17, z: 22, up: 2.2 }, by: { x: 15, z: 13, up: 2.2 }, to: { x: -12, z: -40, up: 2 } },
];
/** How long each lasts, and how long it takes to go dark and come up again at either end, in seconds. */
export const SHOT = 22;
const DARKENS = 1.2;

/** Where the camera is `t` seconds in, and how dark it has gone between one and the next, 0 to 1. */
export function tour(t: number, shots = SHOTS): View & { dark: number } {
	const i = Math.floor(t / SHOT);
	const { from, by, to } = shots[((i % shots.length) + shots.length) % shots.length];
	const into = t - i * SHOT;
	const k = into / SHOT;
	const mix = (a: number, b: number) => a + (b - a) * k;
	const dark = 1 - Math.min(1, into / DARKENS, (SHOT - into) / DARKENS);
	return { x: mix(from.x, by.x), z: mix(from.z, by.z), up: mix(from.up, by.up), to, dark: i === 0 && into < DARKENS ? 0 : dark };
}
