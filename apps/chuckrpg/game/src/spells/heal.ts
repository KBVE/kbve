import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { Enemy, type Game } from '../game';
import { spelldb } from '../rows';
import { Motes, over } from '../sorcery';
import { words } from '../words';
import { laid, share, there, type Laid } from './laid';

const { power, range } = spelldb.heal;
/** The green and gold of what grows. */
const LIFE = [[1, 0.96, 0.62], [0.42, 0.95, 0.34], [0.08, 0.36, 0.1]] as const;
/** How long the light takes to wind about whom it is laid on, and how long its ribbons are, as a share of their whole way. */
const WINDS = 1.25;
const LONG = 0.42;
const STRANDS = 2;
const STEPS = 72;
const any = () => Math.random() - 0.5;

/** On whom it is laid: one who is hurt, as far as the player's own page can tell. */
const hurt = (game: Game, by?: Caster) => laid(game, range, by, (e) => Enemy[e].hurt > 0);

/** Ribbons of light that go from a hand to someone and wind up about them. `uT` is how far they have got, 0 to 1. */
class Ribbons {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	readonly uniforms = { uFrom: { value: new Vector3() }, uFoot: { value: new Vector3() }, uT: { value: 0 }, uWide: { value: 0.5 }, uHigh: { value: 1.75 } };

	constructor() {
		const g = new BufferGeometry();
		const [at, index]: [number[], number[]] = [[], []];
		for (let s = 0; s < STRANDS; s++)
			for (let i = 0; i <= STEPS; i++) {
				const k = at.length / 3;
				at.push(i / STEPS, -1, s, i / STEPS, 1, s);
				if (i < STEPS) index.push(k, k + 1, k + 2, k + 2, k + 1, k + 3);
			}
		g.setAttribute('position', new BufferAttribute(new Float32Array(at), 3));
		g.setIndex(index);
		this.mesh = new Mesh(
			g,
			new ShaderMaterial({
				...over,
				side: DoubleSide,
				uniforms: this.uniforms,
				vertexShader: /* glsl */ `
uniform vec3 uFrom;
uniform vec3 uFoot;
uniform float uWide;
uniform float uHigh;
varying vec3 vOn;
// The first third of the way is from the hand, and the rest is round them.
vec3 path(float t, float strand) {
	float a0 = atan(uFrom.z - uFoot.z, uFrom.x - uFoot.x) + strand * 3.14159;
	float k = max(0.0, (t - 0.3) / 0.7);
	float a = a0 + k * 11.0;
	vec3 round_ = uFoot + vec3(cos(a) * uWide * (1.0 - 0.35 * k), 0.12 + uHigh * k, sin(a) * uWide * (1.0 - 0.35 * k));
	float h = min(1.0, t / 0.3);
	vec3 thrown = mix(uFrom, round_, h) + vec3(0.0, sin(h * 3.14159) * 0.25, 0.0);
	return t < 0.3 ? thrown : round_;
}
void main() {
	float t = position.x;
	vec3 at = path(t, position.z);
	vec3 along = normalize(path(min(1.0, t + 0.01), position.z) - path(max(0.0, t - 0.01), position.z) + 1e-5);
	vec3 side = normalize(cross(along, cameraPosition - at) + 1e-6);
	float near = min(1.0, distance(cameraPosition, at) / 1.2);
	vOn = position;
	gl_Position = projectionMatrix * viewMatrix * vec4(at + side * position.y * 0.036 * near, 1.0);
}`,
				fragmentShader: /* glsl */ `
uniform float uT;
varying vec3 vOn;
void main() {
	float head = uT * ${(1 + LONG).toFixed(2)};
	float back = (head - vOn.x) / ${LONG.toFixed(2)};
	if (back < 0.0 || back > 1.0) discard;
	float thin = 1.0 - back;
	float r = abs(vOn.y) / max(0.05, thin);
	if (r > 1.0) discard;
	// Toward its tail it comes apart in beads.
	float bead = step(back * 0.9 - 0.25, abs(fract(vOn.x * 46.0) - 0.5) * 2.0);
	vec3 tint = r < 0.38 ? vec3(${LIFE[0].join()}) : mix(vec3(${LIFE[1].join()}), vec3(${LIFE[0].join()}), 0.25 * step(back, 0.12));
	float light = (r < 0.38 ? 1.0 : 0.62) * bead * (0.35 + 0.65 * thin);
	gl_FragColor = vec4(tint * light, light * 0.45);
}`,
			}),
		);
		this.mesh.frustumCulled = this.mesh.visible = false;
	}
}

class Mend implements Look {
	readonly meshes;
	private readonly ribbons = new Ribbons();
	private readonly motes = new Motes();
	private on: { laid: Laid; t: number } | null = null;
	private readonly foot = new Vector3();

	constructor(private readonly game: Game) {
		this.meshes = [this.ribbons.mesh, this.motes.mesh];
	}

	looses(by: Caster): void {
		this.on = { laid: hurt(this.game, by), t: 0 };
	}

	/** Where whom it is laid on stands. */
	private stands({ who, at }: Laid, by: Caster): Vector3 {
		const { feet } = this.game;
		return at ? this.foot.copy(at) : who === 'me' ? this.foot.set(feet.x, feet.y, feet.z) : this.foot.copy(by.foot);
	}

	show(dt: number, _: number, by: Caster, __: number, high: number): Shine | null {
		const { on, motes, ribbons } = this;
		motes.update(dt, high);
		if (on && ((on.t += dt / WINDS) >= 1 || !there(this.game, on.laid))) this.on = null;
		ribbons.mesh.visible = this.on !== null;
		if (!this.on || !on) return null;
		const { t } = on;
		const foot = this.stands(on.laid, by);
		const within = on.laid.who === 'me' || (by.own && on.laid.who === 'caster');
		const { uFoot, uFrom, uHigh, uT, uWide } = ribbons.uniforms;
		uFoot.value.copy(foot);
		if (on.laid.who === 'caster') uFrom.value.set(foot.x + by.way.x, foot.y, foot.z + by.way.z).sub(foot).setY(0).setLength(0.5).add(foot).setY(foot.y + 0.1);
		else uFrom.value.copy(by.hand);
		// Below the player's own eyes, or it would go across all they see.
		[uT.value, uWide.value, uHigh.value] = [t, within ? 1.7 : 0.55, within ? 1.42 : 1.75];
		if (dt && t > 0.2 && (within || Math.random() < 0.75)) {
			const a = Math.random() * Math.PI * 2;
			const r = within ? 0.8 + 0.6 * Math.random() : 0.4;
			motes.add(new Vector3(foot.x + Math.cos(a) * r, foot.y + (within ? 0.7 : 0.1) + t * 1.3 * Math.random(), foot.z + Math.sin(a) * r), new Vector3(any() * 0.2, 0.5 + 0.7 * Math.random(), any() * 0.2), 0.5 + 0.5 * Math.random(), 0.01 + 0.012 * Math.random(), LIFE[Math.random() < 0.35 ? 0 : 1]);
		}
		return { at: new Vector3(foot.x, foot.y + 0.4 + t, foot.z), reach: 5, tint: LIFE[1], much: 1.1 * Math.sin(Math.PI * t) };
	}

	dispose(): void {
		for (const { geometry, material } of [this.ribbons.mesh, this.motes.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

export const heal: Page<Mend> = {
	fills: true,
	stands: false,
	look: (game) => new Mend(game),
	does: (game) => ({
		no: () => (hurt(game).who === 'caster' && game.life.now >= game.life.most ? 'news.unhurt' : null),
		looses(by) {
			const { e, who } = hurt(game, by);
			if (who === 'ally') Enemy[e!].heal(share(power * by.power));
			else if (who === 'caster') game.life.heal(power * by.power);
		},
	}),
	given(game, by) {
		const { e, who } = hurt(game, by);
		if (who === 'ally') Enemy[e!].heal(share(power * by.power));
		else if (who === 'me' && game.life.heal(power * by.power)) game.pack.news.push(words('news.healed'));
	},
};
