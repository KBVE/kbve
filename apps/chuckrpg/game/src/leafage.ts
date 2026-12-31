/** rareicon's leaves, from those in full light to those in the dark of a crown, in summer and as they turn. */
export const SUMMER = [[214, 226, 138], [168, 198, 100], [106, 138, 64], [72, 106, 70], [40, 72, 73], [18, 37, 45]];
export const AUTUMN = [[238, 204, 122], [206, 160, 70], [176, 128, 54], [134, 85, 45], [86, 54, 45], [38, 27, 32]];
export const ramp = (colors: number[][]): string => `vec3[${colors.length}](${colors.map((c) => `vec3(${c.map((v) => (v / 255).toFixed(3)).join()})`).join()})`;

/** How far a tree's leaves have to have turned for one to be brown rather than green, from all of them green to none: the crowns and what falls from them go over alike. */
export const TURNS = [0.35, 0.65];
const smooth = (t: number) => {
	const x = Math.min(1, Math.max(0, (t - TURNS[0]) / (TURNS[1] - TURNS[0])));
	return x * x * (3 - 2 * x);
};

/** How long a leaf is, in metres, and how wide for its length: widest a third of the way along and drawn out to a point. */
export const LEAF = { long: [0.1, 0.15], broad: [0.6, 0.84] };
/** How wide a texel of a spray's picture is on a tree, in metres: leaves elsewhere are drawn in pixels of that size too. */
export const TEXEL = 0.009;

/** The colour of one leaf off a tree turned so far, `tone` from light to dark and `own` its own number, each 0 to 1, in linear 0 to 1. */
export function hue(turned: number, tone: number, own: number): [number, number, number] {
	const step = 0.9 + tone * 2.4;
	const low = Math.floor(step);
	const from = own < smooth(turned) ? AUTUMN : SUMMER;
	return [0, 1, 2].map((k) => (from[low][k] + (from[low + 1][k] - from[low][k]) * (step - low)) / 255) as [number, number, number];
}
