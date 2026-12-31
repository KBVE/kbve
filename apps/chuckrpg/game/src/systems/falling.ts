import { Color, DoubleSide, DynamicDrawUsage, Float32BufferAttribute, InstancedBufferAttribute, InstancedMesh, BufferGeometry, Matrix4, Quaternion, ShaderMaterial, Vector3, type Scene } from 'three';
import { finish, heavens, sky } from '../day';
import type { Game, System } from '../game';
import { LEAF, hue } from '../leafage';
import { KINDS } from '../tree';
import { STUMPS, ground, woods, type Tree } from '../valley';

/** How many leaves are falling or lying about the player at most, and how near the trees they fall from stand, in metres. */
const MOST = 72;
const NEAR = 15;
/** How many come off the trees about the player each second, in a calm and in a gale. */
const RATE = [1.5, 12];
/** How fast one falls, in metres a second, and how long it lies once down, in seconds. */
const FALLS = 0.75;
const LIES = 3;

interface Leaf {
	at: Vector3;
	spin: Vector3;
	turn: Quaternion;
	tint: Color;
	/** Its own number, how long it has been down, and whether it is falling or about at all. */
	own: number;
	down: number;
	live: boolean;
}

/** A leaf of the trees' own shape, widest a third of the way along and drawn out to a point. */
function leaf(): BufferGeometry {
	const long = (LEAF.long[0] + LEAF.long[1]) / 2;
	const half = (long * (LEAF.broad[0] + LEAF.broad[1])) / 4;
	const g = new BufferGeometry();
	g.setAttribute('position', new Float32BufferAttribute([-long / 2, 0, 0, -long / 6, 0, -half, long / 2, 0, 0, -long / 6, 0, half, -long / 6, 0.006, 0, long / 6, 0, -half * 0.7, long / 6, 0, half * 0.7], 3));
	g.setIndex([0, 1, 4, 1, 5, 4, 5, 2, 4, 2, 6, 4, 6, 3, 4, 3, 0, 4]);
	g.computeVertexNormals();
	return g;
}

/** Leaves that come off the trees about the player, drift on the one wind, lie a while and are gone. */
export function falling(game: Game, scene: Scene): System {
	const { feet } = game;
	const stuff = new ShaderMaterial({
		side: DoubleSide,
		uniforms: { ...heavens },
		vertexShader: /* glsl */ `
attribute vec3 aTint;
varying vec3 vTint;
varying vec3 vFace;
varying vec3 vAt;
void main() {
	vec4 at = instanceMatrix * vec4(position, 1.0);
	vAt = at.xyz;
	vFace = normalize(mat3(instanceMatrix) * normal);
	vTint = aTint;
	gl_Position = projectionMatrix * viewMatrix * at;
}`,
		fragmentShader: /* glsl */ `
uniform vec3 uSunlight;
uniform vec3 uSkylight;
varying vec3 vTint;
varying vec3 vFace;
varying vec3 vAt;
${sky}
${finish}
void main() {
	vec3 gaze = vAt - cameraPosition;
	float far = length(gaze);
	vec3 n = normalize(vFace);
	// Light comes through a leaf as well as falling on it.
	vec3 light = uSkylight * 0.75 + uSunlight * (0.35 + 0.65 * abs(dot(n, uKey)));
	gl_FragColor = vec4(few(hazy(graded(vTint * light), gaze / far, far)), 1.0);
}`,
	});
	const mesh = new InstancedMesh(leaf(), stuff, MOST);
	mesh.frustumCulled = false;
	mesh.instanceMatrix.setUsage(DynamicDrawUsage);
	const tints = new InstancedBufferAttribute(new Float32Array(MOST * 3), 3);
	mesh.geometry.setAttribute('aTint', tints);
	// One is drawn from the first, under the ground, so that all is compiled before anyone looks.
	mesh.setMatrixAt(0, new Matrix4().makeTranslation(0, -999, 0));
	mesh.count = 1;
	scene.add(mesh);

	const leaves: Leaf[] = Array.from({ length: MOST }, () => ({ at: new Vector3(), spin: new Vector3(), turn: new Quaternion(), tint: new Color(), own: 0, down: 0, live: false }));
	let near: Tree[] = [];
	const looked = { x: Infinity, z: 0 };
	/** Before the woods are looked through again where there was nothing, as they may not have been there yet. */
	let again = 0;
	let due = 0;
	let now = 0;
	const [place, size, step] = [new Matrix4(), new Vector3(1, 1, 1), new Quaternion()];
	const crowned = (t: Tree) => !['bush', 'pine'].includes(KINDS[t.kind].build) && !KINDS[t.kind].dead;

	function shed(): void {
		const free = leaves.find((l) => !l.live);
		if (!free || !near.length) return;
		const t = near[Math.floor(Math.random() * near.length)];
		if (STUMPS.has(`${t.x},${t.z}`)) return;
		const [turn, out] = [Math.random() * Math.PI * 2, Math.sqrt(Math.random()) * 2.8 * t.size];
		free.at.set(t.x + Math.cos(turn) * out, t.y + (3 + Math.random() * 3.5) * t.size, t.z + Math.sin(turn) * out);
		free.spin.set(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).multiplyScalar(9);
		free.turn.setFromAxisAngle(free.spin.clone().normalize(), Math.random() * 6.28);
		free.own = Math.random();
		free.down = 0;
		free.live = true;
		// Of the colour of its tree's leaves, most often one already turning.
		free.tint.setRGB(...hue(t.turned + 0.15, Math.random(), free.own));
	}

	return (dt) => {
		now += dt;
		if (Math.hypot(feet.x - looked.x, feet.z - looked.z) > 4 || (!near.length && (again -= dt) < 0)) {
			[looked.x, looked.z, again] = [feet.x, feet.z, 2];
			near = woods().filter((t) => crowned(t) && Math.hypot(t.x - feet.x, t.z - feet.z) < NEAR);
		}
		const { way, strength } = game.wind;
		due += dt * (RATE[0] + (RATE[1] - RATE[0]) * strength * strength);
		for (; due >= 1; due--) shed();
		let n = 0;
		for (const l of leaves) {
			if (!l.live) continue;
			const floor = ground(l.at);
			if (l.down > 0 || l.at.y <= floor) {
				l.down += dt;
				l.at.y = floor + 0.01;
				if (l.down > LIES || Math.hypot(l.at.x - feet.x, l.at.z - feet.z) > NEAR + 15) l.live = false;
			} else {
				// It drifts with the wind, flutters as it goes, and turns over and over.
				const gust = strength * (0.55 + 0.45 * Math.sin(now * 0.9 + l.at.x * 0.13 + l.own * 6));
				const flutter = Math.sin(now * (2.5 + l.own * 2) + l.own * 40);
				l.at.x += (way.x * gust * 1.1 + flutter * 0.35 * way.y) * dt;
				l.at.z += (way.y * gust * 1.1 - flutter * 0.35 * way.x) * dt;
				l.at.y -= FALLS * (0.7 + 0.5 * (1 + flutter) / 2) * dt;
				l.turn.multiply(step.setFromAxisAngle(size.copy(l.spin).normalize(), l.spin.length() * dt * (0.4 + gust)));
				size.set(1, 1, 1);
			}
			// Once down it lies flat, and then sinks out of sight.
			const lying = l.down > 0 ? step.identity() : l.turn;
			const gone = Math.max(0, l.down - LIES + 1);
			place.compose(l.at.clone().setY(l.at.y - gone * 0.02), lying, size.setScalar(1));
			tints.setXYZ(n, l.tint.r, l.tint.g, l.tint.b);
			mesh.setMatrixAt(n++, place);
		}
		mesh.count = Math.max(1, n);
		if (!n) mesh.setMatrixAt(0, place.makeTranslation(0, -999, 0));
		mesh.instanceMatrix.needsUpdate = true;
		tints.needsUpdate = true;
	};
}
