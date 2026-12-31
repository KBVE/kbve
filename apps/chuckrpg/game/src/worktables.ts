/** Where a leatherworker's and a tailor's things stand, behind the smithy, and which way what is worked on them looks. */
export interface Board {
	at: 'tanning-rack' | 'workbench';
	skill: 'leatherworking' | 'tailoring';
	x: number;
	z: number;
	yaw: number;
	/** How high its middle is, how far it leans back from upright, in radians, and how wide and high what is worked on it is, in metres. */
	high: number;
	leans: number;
	size: [number, number];
	/** What of it nothing goes through: how wide, deep and high, and how far behind its foot the middle of that is, in metres. */
	solid: { w: number; d: number; high: number; behind: number };
}
export const BOARDS: readonly Board[] = [
	{ at: 'tanning-rack', skill: 'leatherworking', x: -3.7, z: 80.4, yaw: Math.PI / 2, high: 1.12, leans: 0.14, size: [0.78, 0.86], solid: { w: 1.36, d: 0.86, high: 1.7, behind: 0.4 } },
	{ at: 'workbench', skill: 'leatherworking', x: -3.5, z: 83, yaw: Math.PI / 2, high: 0.9, leans: Math.PI / 2, size: [0.6, 0.38], solid: { w: 1.25, d: 0.62, high: 0.9, behind: 0 } },
	{ at: 'workbench', skill: 'tailoring', x: -3.5, z: 88.5, yaw: Math.PI / 2, high: 0.9, leans: Math.PI / 2, size: [0.6, 0.38], solid: { w: 1.35, d: 0.66, high: 0.9, behind: 0 } },
];

/** What stops whoever walks into them, by the middle of each. */
export const TABLES = BOARDS.map(({ x, z, yaw, solid: { behind, ...size } }) => ({ x: x - Math.sin(yaw) * behind, z: z - Math.cos(yaw) * behind, yaw, ...size }));
