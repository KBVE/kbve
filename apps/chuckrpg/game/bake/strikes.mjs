// Fits three cuts to the character's own arm, as src/strikes.json: node bake/strikes.mjs
//
// A captured swing turns the whole body through a third of a circle. A player's view stays put, so a wrist
// asked for the same blade cannot give it. Here each cut is an arc through what the player looks at, its edge
// leading, and the hand is moved to wherever the arm can hold the blade so.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { Object3D, Vector3 } from 'three';
import { createServer } from 'vite';

const here = import.meta.dirname;
const vite = await createServer({ root: join(here, '..'), server: { middlewareMode: true, hmr: false, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } });
const { Arm, STRIKING } = await vite.ssrLoadModule('/src/arms.ts');
const { wielding } = await vite.ssrLoadModule('/src/moves.ts');
const { HANDLE, SLANT } = await vite.ssrLoadModule('/src/sword.ts');

const doc = await new NodeIO().registerExtensions(ALL_EXTENSIONS).read(join(here, '../public/models/character.glb'));
const build = (n) => {
	const o = new Object3D();
	o.name = n.getName();
	o.position.fromArray(n.getTranslation());
	o.quaternion.fromArray(n.getRotation());
	o.scale.fromArray(n.getScale());
	for (const c of n.listChildren()) o.add(build(c));
	return o;
};
const rig = new Object3D();
rig.add(...doc.getRoot().listScenes()[0].listChildren().map(build));
rig.rotation.y = Math.PI;
rig.position.set(0, -1.62, 0.02);
const arm = new Arm(rig, 'r', STRIKING);
const sword = new Object3D();
arm.hold(sword, HANDLE, SLANT);

const TIMES = [0, 0.045, 0.08, 0.105, 0.13, 0.165, 0.22];
/** `travel` is the way the tip goes across the view; `from` and `to` how far round the blade points, in degrees; `hand` the wrist's way. */
const CUTS = [
	{ name: 'slash', travel: [-1, -0.25, 0], from: -60, to: 55, hand: [[0.27, -0.12, -0.4], [0.2, -0.16, -0.5], [0.02, -0.2, -0.42]] },
	{ name: 'backhand', travel: [1, -0.35, 0], from: -75, to: 40, hand: [[0.02, -0.1, -0.4], [0.17, -0.14, -0.5], [0.27, -0.2, -0.42]] },
	{ name: 'chop', travel: [-0.35, -1, 0], from: -80, to: 25, hand: [[0.17, 0.02, -0.36], [0.1, -0.08, -0.5], [0.03, -0.24, -0.46]] },
];
const AHEAD = new Vector3(0, 0.12, -1).normalize();
const deg = (r) => (r * 180) / Math.PI;

const out = [];
for (const { name, travel, from, to, hand } of CUTS) {
	const across = new Vector3(...travel).normalize();
	const keys = [];
	let drift = [0, 0, 0, 0];
	TIMES.forEach((t, i) => {
		const s = i / (TIMES.length - 1);
		const a = ((from + (to - from) * s) * Math.PI) / 180;
		const blade = AHEAD.clone().multiplyScalar(Math.cos(a)).addScaledVector(across, Math.sin(a)).normalize();
		const lead = AHEAD.clone().multiplyScalar(-Math.sin(a)).addScaledVector(across, Math.cos(a));
		const [p, q, r] = hand;
		const at = p.map((_, k) => p[k] * (1 - s) ** 2 + (2 * q[k] - (p[k] + r[k]) / 2) * 2 * s * (1 - s) + r[k] * s * s);
		const tried = ([x, y, z, roll]) => {
			const where = [at[0] + x, at[1] + y, at[2] + z];
			const knuckles = lead.clone().applyAxisAngle(blade, roll);
			const aim = arm.aim(wielding(where, blade.toArray(), knuckles.toArray()));
			arm.apply(aim.at, aim.turn, 1);
			rig.updateMatrixWorld(true);
			const off = { blade: deg(new Vector3(0, 1, 0).transformDirection(sword.matrixWorld).angleTo(blade)), edge: deg(new Vector3(0, 0, -1).transformDirection(sword.matrixWorld).angleTo(lead)) };
			const moved = Math.hypot(x, y, z) * 100;
			const jumped = Math.hypot(x - drift[0], y - drift[1], z - drift[2]) * 100 + Math.abs(roll - drift[3]) * 6;
			return { where, knuckles, off, cost: off.blade ** 2 + (0.35 * off.edge) ** 2 + (1.2 * moved) ** 2 + (i ? (1.2 * jumped) ** 2 : 0) };
		};
		let best = drift;
		let least = tried(best);
		for (let size = 0.06; size > 0.002; size *= 0.7)
			for (let round = 0; round < 4; round++)
				for (let k = 0; k < 4; k++)
					for (const way of [size, -size]) {
						const next = best.slice();
						next[k] += k === 3 ? way * 8 : way;
						const got = tried(next);
						if (got.cost < least.cost) [least, best] = [got, next];
					}
		drift = best;
		keys.push([t, ...[...least.where, ...blade.toArray(), ...least.knuckles.toArray()].map((v) => Number(v.toFixed(3)))]);
		console.log(name, t, 'hand', least.where.map((v) => v.toFixed(2)).join(' '), 'blade off', least.off.blade.toFixed(0), 'edge off', least.off.edge.toFixed(0), JSON.stringify(arm.strain));
	});
	out.push({ name, keys });
}
writeFileSync(join(here, '../src/strikes.json'), `[\n${out.map((s) => JSON.stringify(s)).join(',\n')}\n]\n`);
await vite.close();
