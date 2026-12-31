import { BufferAttribute, BufferGeometry, DynamicDrawUsage, InstancedBufferAttribute, InstancedMesh, Matrix4, Mesh, ShaderMaterial, Shape, ShapeGeometry, Vector3, type Scene } from 'three';
import { ANGLES, Angling, CASTS, CATCH, GIANT, Shoal, reached, type Breed, type Fish } from '../angling';
import { along, asked, ease, free, pays, trade } from '../craft';
import { FISH, ROD, ball, fish, inked, inks, part, rod, tube, whole } from '../gear';
import type { Game, System } from '../game';
import { nameFor } from '../pack';
import { blend, wielding, type Aim } from '../moves';
import { surface } from '../psx';
import { Tooled, bender } from '../tooled';
import { TARN, flooded, ground, tarn } from '../valley';
import { dents } from '../vein';
import { words } from '../words';
import { RINGS } from './tarn';

/** How near the water someone has to be to fish it, and how far off the player can be for its fish to go about, in metres. */
const REACH = 7;
const NEAR = 60;
/** How many fish there are, how deep water has to be for one, and how long one looks from above, in metres. */
const MANY = 34;
const DEEP = 0.25;
const LONG = 0.74;
/** The rod held out over the water, back over the shoulder, flung forward, struck, and where it comes from. */
const READY = wielding([0.21, -0.25, -0.4], [-0.1, 0.2, -0.97], [0, -0.97, -0.2]);
const DRAWN = wielding([0.24, -0.02, -0.26], [0.16, 0.86, 0.5], [0, 0.5, -0.86]);
const FLUNG = wielding([0.16, -0.22, -0.52], [-0.06, 0.12, -0.99], [0, -0.99, -0.12]);
const STRUCK = wielding([0.2, -0.12, -0.36], [-0.1, 0.8, -0.6], [0, -0.6, -0.8]);
const SLUNG = wielding([0.2, 0.1, 0.02], [-0.25, 0.55, 0.8], [0, 1, 0]);
/** How far to either side the rod is drawn by the fish, in metres at the fist. */
const SWAYS = 0.12;
/** How long the float is in the air, a fish on its way out of the water, and how long it hangs there to be seen, in seconds. */
const FLIES = 0.55;
const RISES = 0.5;
const HANGS = 1.3;
/** How many pieces the line is drawn in, how much hangs from the rod when it is in, how wide it is and is drawn at least for each metre off, in metres. */
const STEPS = 16;
const SHORT = 0.42;
const THIN = 0.0016;
const SEEN = 0.0011;
/** How large the float is, and is drawn at least for each metre it is off, in metres. */
const FLOAT = 0.02;
const SPECK = 0.0095;
/** How far a rod's tip bends at the most, in metres. */
const BENDS = 0.55;

/** A fish from above, its head toward +x, of length 1. */
function outline(): BufferGeometry {
	const s = new Shape();
	s.moveTo(0.5, 0);
	s.quadraticCurveTo(0.42, 0.1, 0.18, 0.105);
	s.quadraticCurveTo(-0.1, 0.09, -0.34, 0.022);
	s.lineTo(-0.5, 0.1);
	s.lineTo(-0.45, 0);
	s.lineTo(-0.5, -0.1);
	s.lineTo(-0.34, -0.022);
	s.quadraticCurveTo(-0.1, -0.09, 0.18, -0.105);
	s.quadraticCurveTo(0.42, -0.1, 0.5, 0);
	return new ShapeGeometry(s, 4).rotateX(-Math.PI / 2);
}

/** What the fish of the tarn are seen as: shadows under its surface, which hides them where it is looked along. */
const shadows = (): ShaderMaterial =>
	new ShaderMaterial({
		transparent: true,
		depthWrite: false,
		uniforms: { uNow: { value: 0 } },
		vertexShader: /* glsl */ `
// How fast it goes, a number of its own, and how deep the water is.
attribute vec3 aSwims;
uniform float uNow;
varying float vShows;
varying float vDeep;
void main() {
	vDeep = aSwims.z;
	vec3 p = position;
	// The bend runs down it, wider toward the tail.
	p.z += sin(uNow * (3.0 + 9.0 * aSwims.x) + aSwims.y + p.x * 5.0) * 0.05 * (0.6 - p.x);
	vec4 at = instanceMatrix * vec4(p, 1.0);
	vec3 gaze = cameraPosition - at.xyz;
	float far = length(gaze);
	vShows = smoothstep(0.07, 0.24, gaze.y / far) * (1.0 - smoothstep(16.0, 26.0, far));
	gl_Position = projectionMatrix * viewMatrix * at;
}`,
		fragmentShader: /* glsl */ `
varying float vShows;
varying float vDeep;
void main() {
	if (vShows < 0.02) discard;
	// Dark over the bed where that shows, and a pale back over black water.
	float black = smoothstep(0.3, 0.55, vDeep);
	gl_FragColor = vec4(mix(vec3(0.02, 0.03, 0.028), vec3(0.34, 0.41, 0.34), black), mix(0.8, 0.5, black) * vShows);
}`,
	});

/** The fishing rod, its line and float, and the fish of the tarn. */
export function fishing(game: Game, scene: Scene): System {
	const { feet, me, pack, skills, stage } = game;
	const { camera } = stage;
	const { right } = game.hands;
	const t = trade();
	game.trades.push(t);
	const level = tarn();
	const shoal = new Shoal(MANY, () => ({ x: TARN.x + (Math.random() - 0.5) * 2 * TARN.wide, z: TARN.z + (Math.random() - 0.5) * 2 * TARN.long }), (x, z) => flooded(x, z) > DEEP, Math.random);
	const under = new InstancedMesh(outline(), shadows(), MANY);
	under.frustumCulled = false;
	// After the water they are under.
	under.renderOrder = 1;
	const swims = new InstancedBufferAttribute(new Float32Array(MANY * 3).map((_, i) => (i % 3 === 1 ? i * 1.7 : 0)), 3).setUsage(DynamicDrawUsage);
	under.geometry.setAttribute('aSwims', swims);
	under.instanceMatrix.setUsage(DynamicDrawUsage);

	const stuff = surface({ map: inks(), smooth: true });
	const float = new Mesh(whole([part(ball(1), 'red', [0, 0.25, 0], [0, 0, 0], [1, 0.8, 1]), part(ball(0.98), 'linen', [0, -0.15, 0], [0, 0, 0], [1, 0.9, 1]), part(tube(0.12, 0.16, 1.3, 5), 'dark', [0, 1.2, 0])]), stuff);
	const line = new Mesh(new BufferGeometry(), stuff);
	const corners = STEPS * 6;
	for (const name of ['position', 'normal']) line.geometry.setAttribute(name, new BufferAttribute(new Float32Array(corners * 3), 3).setUsage(DynamicDrawUsage));
	line.geometry.setAttribute('uv', new BufferAttribute(new Float32Array(Array.from({ length: corners }, () => inked('linen', 0.5, 0.5)).flat()), 2));
	line.frustumCulled = false;
	const shapes = { salmon: fish('salmon'), perch: fish('perch'), 'raw-trout': fish('raw-trout'), 'old-mossback': fish('old-mossback') };
	const caught = new Mesh<BufferGeometry>(shapes.salmon, surface({ map: inks(), smooth: true, shine: 0.2 }));
	scene.add(under, float, line, caught);
	float.visible = line.visible = caught.visible = false;

	const pole = new Mesh(rod(), surface({ map: inks(), smooth: true, place: camera.matrixWorld }));
	pole.position.y = -ROD.held;
	pole.visible = pole.frustumCulled = false;
	pole.renderOrder = -2;
	right.grip.add(pole);
	game.later.push(pole, float, line, caught);
	const bow = bender(pole, ROD.long, 0.4, BENDS);

	/** How far back the rod is held for a cast, 0 to 1, or null; and what there is of one: where the float is to come down, how long it has been in the air, the work of it and the fish it draws. */
	let power: number | null = null;
	let cast: { from: Vector3; to: Vector3; flies: number; work: Angling; comes: Fish | null; there: Vector3; long: number; round: number; rings: number; waits: number } | null = null;
	/** One that is out of the water, for how long, and from where. */
	let lifted: { t: number; from: Vector3; breed: Breed } | null = null;
	let struck = 0;

	const rest = (): Aim => {
		const aim = blend(right.aim(READY), right.aim(DRAWN), power === null ? 0 : power ** 0.7);
		const plays = cast?.work.phase === 'plays' ? cast.work : null;
		const up = lifted ? 0.8 : plays ? 0.25 + 0.55 * plays.strain : 0;
		const on = up ? blend(aim, right.aim(STRUCK), up) : aim;
		if (plays) on.at.x -= plays.side * SWAYS;
		return on;
	};
	const hand = new Tooled(game, pole, rest, SLUNG);

	const tip = new Vector3();
	const look = new Vector3();
	/** Where the end of the rod is in the valley, which the hands are not drawn in. */
	function tipped(): void {
		pole.updateWorldMatrix(true, false);
		tip.set(0, ROD.long, -bow.off(ROD.long)).applyMatrix4(pole.matrixWorld);
		tip.x *= stage.spread;
		tip.y *= stage.spread;
		tip.applyMatrix4(camera.matrixWorld);
	}

	const [p, q, ahead, side, eye] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	/** Draws the line from the rod to `end`, hanging `sags` metres below straight at its middle. */
	function strung(end: Vector3, sags: number): void {
		const [at, normal] = ['position', 'normal'].map((name) => line.geometry.getAttribute(name) as BufferAttribute);
		const on = (k: number, to: Vector3) => {
			const s = k / STEPS;
			to.copy(tip).lerp(end, s);
			to.y -= sags * 4 * s * (1 - s);
			// It lies on the water rather than in it.
			if (flooded(to.x, to.z) > 0) to.y = Math.max(to.y, level + 0.006);
			return to;
		};
		for (let k = 0; k < STEPS; k++) {
			on(k, p);
			on(k + 1, q);
			ahead.subVectors(q, p);
			eye.subVectors(camera.position, p);
			side.crossVectors(ahead, eye).normalize();
			const [a, b] = [p, q].map((v) => Math.max(THIN, SEEN * v.distanceTo(camera.position)) / 2);
			eye.normalize();
			const put = (i: number, v: Vector3, by: number) => {
				at.setXYZ(k * 6 + i, v.x + side.x * by, v.y + side.y * by, v.z + side.z * by);
				normal.setXYZ(k * 6 + i, eye.x, eye.y, eye.z);
			};
			put(0, p, -a);
			put(1, p, a);
			put(2, q, -b);
			put(3, q, -b);
			put(4, p, a);
			put(5, q, b);
		}
		at.needsUpdate = normal.needsUpdate = true;
	}

	/** Where on the water the look is, if someone could fish there. */
	function water(): boolean {
		if (Math.hypot(feet.x - TARN.x, feet.z - TARN.z) > NEAR || look.y > -0.01) return false;
		const far = (level - camera.position.y) / look.y;
		if (far < 0 || far > 40 || flooded(camera.position.x + look.x * far, camera.position.z + look.z * far) < 0.05) return false;
		// A cast has to come down in water from there.
		return flooded(feet.x + (look.x / Math.hypot(look.x, look.z)) * REACH, feet.z + (look.z / Math.hypot(look.x, look.z)) * REACH) > 0;
	}

	function throws(): void {
		const far = reached(power!);
		power = null;
		const [x, z] = [feet.x - Math.sin(me.yaw) * far, feet.z - Math.cos(me.yaw) * far];
		const to = new Vector3(x, flooded(x, z) > 0.05 ? level : ground({ x, z }), z);
		hand.does([
			{
				long: 0.13,
				to: () => right.aim(FLUNG),
				does: () => {
					cast = { from: tip.clone(), to, flies: 0, work: new Angling(ease(CATCH, skills.level('fishing')), Math.random), comes: null, there: to.clone(), long: far, round: me.yaw, rings: 0, waits: 0 };
				},
			},
			{ long: 0.22, to: () => right.aim(FLUNG) },
		]);
	}

	/** Wears the rod: a lost fish more than one that is landed. */
	function worn(good: boolean, a: Breed['a']): void {
		const laid = pack.tool(ANGLES);
		const much = dents(a, skills.level('fishing'), good);
		if (laid && !pack.dent(laid, Math.floor(much) + (Math.random() < much % 1 ? 1 : 0))) hand.put();
	}

	function goes(dt: number, now: number, strikes: boolean, holds: boolean): void {
		const c = cast!;
		if (c.flies < 1) {
			c.flies = Math.min(1, c.flies + dt / FLIES);
			c.there.copy(c.from).lerp(c.to, c.flies);
			c.there.y += Math.sin(c.flies * Math.PI) * 0.12 * c.long;
			if (c.flies < 1) return;
			c.there.copy(c.to);
			if (flooded(c.to.x, c.to.z) <= 0.05) {
				pack.news.push(words('news.cast_dry'));
				cast = null;
				return;
			}
			RINGS.add(c.there, now, 1.2);
			if (shoal.falls(c.there)) pack.news.push(words('news.cast_scares'));
			return;
		}
		const { work } = c;
		if (strikes) {
			if (work.phase === 'waits') {
				cast = null;
				return;
			}
			const how = work.strike();
			struck = 0.3;
			if (how === 'scared') {
				pack.news.push(words('news.fish_scared'));
				if (c.comes) shoal.scares(c.comes, c.there);
				c.comes = null;
			} else if (how === 'hooked') {
				pack.news.push(words('news.fish_hooked'));
				RINGS.add(c.there, now, 1.6);
				[c.long, c.round] = [Math.hypot(c.there.x - feet.x, c.there.z - feet.z), Math.atan2(feet.x - c.there.x, feet.z - c.there.z)];
			}
		}
		if (work.phase === 'waits') {
			c.waits += dt;
			c.comes ??= shoal.drawn(c.there, c.waits, skills.level('fishing'));
			if (c.comes?.shy) c.comes = null;
			if (shoal.update(dt, c.comes, c.there) && c.comes) {
				// Which it is decides how it bites and fights; what was done wrong before it came still counts.
				const { flaws } = work;
				c.work = new Angling(ease(c.comes.breed.a, skills.level('fishing')), Math.random, c.comes.breed);
				c.work.flaws = flaws;
				c.work.comes();
			}
		} else shoal.update(dt, c.comes, work.phase === 'plays' ? null : c.there);
		const what = work.update(dt, holds);
		if (what === 'nibble') RINGS.add(c.there, now, 0.45);
		else if (what === 'bite') RINGS.add(c.there, now, 1.3);
		else if (what === 'missed') {
			pack.news.push(words('news.fish_missed'));
			if (c.comes) shoal.scares(c.comes, c.there);
			c.comes = null;
		}
		if (work.phase === 'plays') {
			// It comes in as it tires, and goes from side to side as far as the line lets it.
			const far = Math.max(1.6, c.long * (1 - 0.75 * work.tired));
			const round = c.round + work.side * 0.5;
			const [x, z] = [feet.x - Math.sin(round) * far, feet.z - Math.cos(round) * far];
			if (flooded(x, z) > 0.08) c.there.set(x, level, z);
			if (c.comes) {
				const f = c.comes;
				[f.x, f.z] = [c.there.x, c.there.z];
				f.yaw = Math.atan2(-Math.cos(round), -Math.sin(round)) + work.side * 1.1 + Math.sin(now * 9) * 0.25;
				f.pace = 0.5 + work.runs * 1.5;
			}
			c.rings -= dt * (0.6 + work.runs);
			if (c.rings < 0) {
				RINGS.add(c.there, now, 0.7 + work.runs * 0.7);
				c.rings = 0.32;
			}
		}
		if (what === 'breaks' || what === 'slips') {
			pack.news.push(words(what === 'breaks' ? 'news.line_breaks' : 'news.hook_slips'));
			if (c.comes) shoal.scares(c.comes, feet);
			cast = null;
			worn(false, work.breed.a);
		} else if (what === 'landed') {
			lifted = { t: 0, from: c.there.clone(), breed: work.breed };
			caught.geometry = shapes[work.breed.ref];
			RINGS.add(c.there, now, 1.8);
			if (c.comes) shoal.gone(c.comes);
			pays(game, 'fishing', work.breed.a, work.spotless);
			const what = nameFor(work.breed.ref);
			pack.news.push(work.breed === GIANT ? words('news.fish_giant', { what }) : words(work.spotless ? 'news.fish_spotless' : 'news.fish_landed', { what }));
			cast = null;
			worn(true, work.breed.a);
		}
	}

	const place = new Matrix4();
	const size = new Vector3();
	const bait = new Vector3();
	return (dt, now) => {
		const { asks, holds, strikes } = asked(t);
		const near = Math.hypot(feet.x - TARN.x, feet.z - TARN.z) < NEAR;
		under.visible = near;
		if (!near && !hand.out) {
			t.at = t.out = false;
			t.says = [];
			t.gauge = null;
			return;
		}
		camera.getWorldDirection(look);
		const has = !!pack.tool(ANGLES);
		t.at = !hand.out && free(game) && water();
		if (t.at && asks) has ? hand.take() : pack.news.push(words('news.no_rod'));
		const stays = hand.out && !hand.leaving;
		if (stays && ((asks && !t.at && !lifted) || game.life.dead !== null || game.rides || (cast ? Math.hypot(feet.x - cast.to.x, feet.z - cast.to.z) > CASTS.most + 4 : !near))) {
			if (cast?.comes) shoal.scares(cast.comes, feet);
			cast = null;
			power = null;
			hand.put();
		} else if (stays) {
			if (power !== null) {
				if (holds) power = Math.min(1, power + dt / CASTS.fills);
				else throws();
			} else if (strikes && !cast && !lifted && hand.ready) power = 0;
		}
		if (cast) goes(dt, now, strikes, holds);
		else shoal.update(dt, null, null);
		struck = Math.max(0, struck - dt);
		if (lifted && (lifted.t += dt) > RISES + HANGS) lifted = null;
		hand.update(dt);

		const plays = cast?.work.phase === 'plays' ? cast.work : null;
		bow.by(plays ? 0.2 + 0.8 * plays.strain : lifted ? 0.35 : struck ? 0.3 : 0);
		line.visible = float.visible = pole.visible;
		caught.visible = lifted !== null && pole.visible;
		if (pole.visible) {
			tipped();
			// Hanging from the rod, it swings a little.
			bait.copy(tip).add(p.set(Math.sin(now * 1.7) * 0.03, -SHORT, Math.cos(now * 1.3) * 0.03));
			if (cast) bait.copy(cast.there);
			if (cast && cast.flies === 1) bait.y += -0.09 * cast.work.dips + 0.006 * Math.sin(now * 2.1);
			if (lifted) {
				const s = Math.min(1, lifted.t / RISES);
				// It is held up before the eye.
				bait.copy(camera.position).addScaledVector(q.set(-Math.sin(me.yaw), 0, -Math.cos(me.yaw)), 1.25).setY(camera.position.y + 0.12);
				bait.lerpVectors(lifted.from, bait, s * s * (3 - 2 * s));
				bait.y += Math.sin(s * Math.PI) * 0.3;
				caught.position.copy(bait);
				caught.position.y -= FISH[lifted.breed.ref].long / 2;
				// It hangs by its mouth and kicks.
				caught.rotation.set(0, me.yaw + Math.sin(now * 5) * 0.25, Math.PI / 2 + Math.sin(now * 17) * 0.13 * Math.max(0, 1 - lifted.t / (RISES + HANGS)));
			}
			strung(bait, cast ? (cast.flies < 1 ? 0.05 * cast.long : plays ? 0.12 * (1 - plays.strain) * cast.long * 0.5 : 0.045 * cast.long) : 0);
			float.position.copy(bait);
			float.scale.setScalar(Math.max(FLOAT, SPECK * bait.distanceTo(camera.position)));
			float.visible = !plays && !lifted;
			if (cast && cast.flies === 1) float.position.y += (0.35 - 2.3 * cast.work.dips) * float.scale.x;
			float.rotation.set(cast ? 0.15 * Math.sin(now * 1.9) : 0, 0, cast ? 0.12 * Math.sin(now * 2.3) : 0);
		}
		if (near) {
			(under.material as ShaderMaterial).uniforms.uNow.value = now;
			shoal.fish.forEach((f, i) => {
				under.setMatrixAt(i, place.makeRotationY(-f.yaw).scale(size.setScalar(LONG * f.breed.size)).setPosition(f.x, level + 0.004, f.z));
				swims.setX(i, Math.min(1.4, f.pace));
				swims.setZ(i, flooded(f.x, f.z));
			});
			under.instanceMatrix.needsUpdate = swims.needsUpdate = true;
		}
		t.out = hand.out;
		t.gauge = !hand.out || hand.leaving ? null : power !== null ? { heat: power, band: { low: 0, high: 1 }, done: 0, flaws: 0 } : plays ? { heat: plays.strain, band: plays.band, done: plays.tired, flaws: plays.flaws } : null;
		t.says = says(has);
	};

	/** What E and the mouse would do. */
	function says(has: boolean): [string, string][] {
		const at = skills.level('fishing');
		if (hand.out) {
			if (hand.leaving || lifted) return [];
			const phase = cast?.work.phase;
			const holding = words('keys.hold', { key: words('keys.click') });
			const skill = words('prompts.fish_skill', { level: at, much: along(skills, 'fishing', at) });
			const does: [string, string] = !cast ? [holding, words(power === null ? 'prompts.fish_cast' : 'prompts.fish_lets')] : phase === 'plays' ? [holding, words('prompts.fish_plays')] : [words('keys.click'), words(phase === 'waits' ? 'prompts.fish_reels' : 'prompts.fish_strikes')];
			return [[does[0], phase === 'plays' ? does[1] : `${does[1]} · ${skill}`], ['E', words('prompts.stow_rod')]];
		}
		if (!t.at) return [];
		return [['E', has ? words('prompts.fish_begin') : words('prompts.fish_no_rod', { what: words('prompts.fish_begin') })]];
	}
}
