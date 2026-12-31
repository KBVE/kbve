import { Vector3 } from 'three';

/** How long a day is, in seconds: as long as rareicon's, so a second is a minute there. */
export const DAY = 24 * 60;
/** How long a row's milliseconds of world time are here, in seconds. */
export const lasts = (ms: number): number => (ms / 86_400_000) * DAY;
/** The hour a new game begins at. */
export const MORNING = 8.4;

/** Which way the sun comes up, and where it stands at noon, seen from above: it rises and sets along the valley. */
const EAST = new Vector3(0.25, 0, -0.97).normalize();
const SOUTH = new Vector3(-0.97, 0, -0.25).normalize();
const UP = new Vector3(0, 1, 0);
/** How far its path leans from upright, and how far it runs to the side of the sky's middle, in radians. */
const LEAN = 0.61;
const ASIDE = 0.21;
/** What the sky turns about. */
export const POLE = UP.clone().multiplyScalar(Math.sin(LEAN)).addScaledVector(SOUTH, -Math.cos(LEAN));
const NOON = UP.clone().multiplyScalar(Math.cos(LEAN)).addScaledVector(SOUTH, Math.sin(LEAN));
/** How far behind the place across from the sun the moon is, in radians. */
const LAGS = 0.5;
/** Where on the path both come up and go down, if no hill were in the way. */
export const UPS = -0.15;
export const DOWNS = Math.PI + 0.15;

/** The way to a place on the path: 0 is east, and half of pi is noon. */
export const way = (angle: number, to = new Vector3()): Vector3 =>
	to
		.copy(POLE)
		.multiplyScalar(Math.sin(ASIDE))
		.addScaledVector(EAST, Math.cos(ASIDE) * Math.cos(angle))
		.addScaledVector(NOON, Math.cos(ASIDE) * Math.sin(angle));

const TURN = Math.PI * 2;
/** An angle as it lies about noon, from midnight to midnight. */
const round = (angle: number) => ((((angle + Math.PI / 2) % TURN) + TURN) % TURN) - Math.PI / 2;

type Rgb = readonly [number, number, number];
/** The colours of a sky. */
interface Tints {
	/** Overhead, at the foot of the sky, and about the sun. */
	zenith: Rgb;
	haze: Rgb;
	glow: Rgb;
	/** What falls on the land from the sun and from all of the sky, and on clouds. */
	sun: Rgb;
	sky: Rgb;
	cloud: Rgb;
}

/** What the sky is like by how high the sun is, from the depth of night to noon. */
const TINTS: readonly (readonly [number, Tints])[] = [
	[-0.44, { zenith: [0.014, 0.021, 0.046], haze: [0.042, 0.054, 0.084], glow: [0, 0, 0], sun: [0, 0, 0], sky: [0.33, 0.41, 0.6], cloud: [0, 0, 0] }],
	[-0.17, { zenith: [0.06, 0.075, 0.15], haze: [0.17, 0.14, 0.18], glow: [0.4, 0.13, 0.05], sun: [0, 0, 0], sky: [0.56, 0.6, 0.8], cloud: [0.4, 0.12, 0.08] }],
	[0.02, { zenith: [0.13, 0.16, 0.25], haze: [0.4, 0.29, 0.24], glow: [0.72, 0.32, 0.09], sun: [0.7, 0.28, 0.1], sky: [0.8, 0.79, 0.94], cloud: [0.95, 0.42, 0.2] }],
	[0.3, { zenith: [0.18, 0.26, 0.37], haze: [0.5, 0.46, 0.39], glow: [0.52, 0.31, 0.11], sun: [1.14, 0.8, 0.48], sky: [0.76, 0.8, 0.9], cloud: [0.98, 0.78, 0.55] }],
	[0.76, { zenith: [0.19, 0.32, 0.46], haze: [0.56, 0.6, 0.6], glow: [0.28, 0.21, 0.1], sun: [1.14, 0.98, 0.78], sky: [0.7, 0.77, 0.87], cloud: [0.96, 0.92, 0.84] }],
];
const MOONLIGHT: Rgb = [0.3, 0.4, 0.62];

const smooth = (lo: number, hi: number, v: number) => {
	const t = Math.min(1, Math.max(0, (v - lo) / (hi - lo)));
	return t * t * (3 - 2 * t);
};

function tints(high: number): Tints {
	const i = Math.max(1, TINTS.findIndex(([at]) => at >= high));
	const last = high > TINTS[TINTS.length - 1][0] ? TINTS.length - 1 : i;
	const [[from, a], [to, b]] = [TINTS[last - 1], TINTS[last]];
	const t = Math.min(1, Math.max(0, (high - from) / (to - from)));
	return Object.fromEntries((Object.keys(a) as (keyof Tints)[]).map((k) => [k, a[k].map((v, c) => v + (b[k][c] - v) * t)])) as unknown as Tints;
}

/** Whichever of the sun and the moon throws the shadows, where it is on the path, and all the light there is. */
export interface Hour extends Tints {
	sunAt: Vector3;
	moonAt: Vector3;
	key: Vector3;
	angle: number;
	/** How dark it is, 0 to 1. */
	night: number;
	/** How much of the sky is clouded, 0 to 1. */
	cover: number;
}

/** What the sky is like `hours` after the first midnight. */
export function hourly(hours: number): Hour {
	const [sun, moon] = [0, Math.PI - LAGS].map((off) => round(((hours - 6) / 12) * Math.PI + off));
	const [sunAt, moonAt] = [way(sun), way(moon)];
	const t = tints(sunAt.y);
	// The one gives way to the other while neither throws a shadow.
	const day = sunAt.y > -0.1;
	const night = 1 - smooth(-0.42, -0.1, sunAt.y);
	const shines = (1 - smooth(-0.42, -0.11, sunAt.y)) * smooth(-0.02, 0.2, moonAt.y);
	const moonlit = (c: Rgb, much: number) => c.map((v, i) => v + MOONLIGHT[i] * much * shines) as unknown as Rgb;
	return {
		...t,
		sunAt,
		moonAt,
		key: day ? sunAt : moonAt,
		angle: day ? sun : moon,
		night,
		sun: day ? (t.sun.map((v) => v * smooth(-0.08, 0.16, sunAt.y)) as unknown as Rgb) : moonlit([0, 0, 0], 1),
		cloud: day ? t.cloud : moonlit(t.cloud, 0.42),
		// Skies clear and close over a few hours.
		cover: 0.5 + 0.28 * Math.sin(hours / 2.9 + 0.6) + 0.22 * Math.sin(hours / 1.27 + 2),
	};
}
