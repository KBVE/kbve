import { BufferAttribute, BufferGeometry, Mesh, Points, Quaternion, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { course } from '../ails';
import { Flight, type Landed } from '../flight';
import { In, Struck, here, type Game } from '../game';
import { needle } from '../needle';
import { scene as shared, surface } from '../psx';
import { spelldb } from '../rows';
import { smite, trunk } from '../smite';
import { BLOW, Motes, Orb, VENOM, over } from '../sorcery';
import type { Target } from '../target';

const ROW = spelldb['venom-bolt'];
const WORTH = ROW.power / BLOW;
/** How long the venom works and how often it takes its `power`, in seconds. */
export const { long: WORKS, every: EVERY } = course('poison');
/** How fast it flies, in metres a second, and how wide it is, in metres. */
const SPEED = 11;
const WIDE = 0.07;
/** How long its splash is seen, in seconds. */
const SPLASHES = 0.4;
/** How many drops fall from one who is poisoned, each second. */
const DRIPS = 16;
const NO_WAY = new Vector3();
const AHEAD = new Vector3(0, 0, 1);
const any = () => Math.random() - 0.5;

/** Venom only works in what has blood, and is not down. */
export const takes = ({ bleeds, fallen }: Pick<Target, 'bleeds' | 'fallen'>): boolean => bleeds && !fallen;

/** Who is poisoned. One who is again starts over, and it takes no more at a time. */
export class Venom<T> {
	readonly all = new Map<number, { of: T; left: number; next: number }>();

	add(e: number, of: T): void {
		const was = this.all.get(e);
		if (was?.of === of) was.left = WORKS;
		else this.all.set(e, { of, left: WORKS, next: EVERY });
	}

	/** Lets it work, on those who `takes` says it still can. Gives whom it hurts now. */
	update(dt: number, takes: (e: number, of: T) => boolean): number[] {
		const hurts: number[] = [];
		for (const [e, v] of this.all) {
			if (!takes(e, v.of)) {
				this.all.delete(e);
				continue;
			}
			v.left -= dt;
			if ((v.next -= dt) <= 1e-6) {
				v.next += EVERY;
				hurts.push(e);
			}
			if (v.left <= 1e-6) this.all.delete(e);
		}
		return hurts;
	}
}
export const works = (e: number, of: Target) => Struck[e] === of && takes(of);

const DROPS = 96;
/** Thick drops that fall, lie a while and are gone: each a hard square of a few pixels. */
export class Drops {
	readonly mesh: Points<BufferGeometry, ShaderMaterial>;
	private readonly all = Array.from({ length: DROPS }, () => ({ at: new Vector3(), speed: new Vector3(), floor: 0, left: 0, size: 0, tint: VENOM[1] as readonly number[] }));
	private next = 0;

	constructor() {
		const g = new BufferGeometry();
		for (const [name, n] of [['position', 3], ['color', 3], ['size', 1]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(DROPS * n), n));
		this.mesh = new Points(
			g,
			new ShaderMaterial({
				...over,
				uniforms: { uHigh: { value: 360 }, uFogRange: shared.uFogRange },
				vertexShader: /* glsl */ `
attribute vec3 color;
attribute float size;
uniform float uHigh;
uniform vec2 uFogRange;
varying vec4 vTint;
void main() {
	vec4 view = viewMatrix * vec4(position, 1.0);
	vTint = vec4(color, 1.0) * (1.0 - smoothstep(uFogRange.x + 4.0, uFogRange.y + 3.0, -view.z));
	gl_Position = size > 0.0 ? projectionMatrix * view : vec4(2.0, 2.0, 2.0, 1.0);
	gl_PointSize = clamp(size * projectionMatrix[1][1] * uHigh * 0.5 / gl_Position.w, 2.0, uHigh * 0.02);
}`,
				fragmentShader: /* glsl */ `
varying vec4 vTint;
void main() {
	gl_FragColor = vTint;
}`,
			}),
		);
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	add(at: Vector3, speed: Vector3, floor: number, size: number): void {
		const d = this.all[this.next++ % DROPS];
		d.at.copy(at);
		d.speed.copy(speed);
		Object.assign(d, { floor: floor + 0.015, left: 1.6 + Math.random(), size, tint: VENOM[Math.random() < 0.65 ? 1 : Math.random() < 0.6 ? 0 : 2] });
	}

	update(dt: number, high: number): void {
		this.mesh.visible = this.all.some((d) => d.left > 0);
		if (!this.mesh.visible) return;
		this.mesh.material.uniforms.uHigh.value = high;
		const [p, c, s] = ['position', 'color', 'size'].map((name) => this.mesh.geometry.getAttribute(name) as BufferAttribute);
		this.all.forEach((d, i) => {
			d.left -= dt;
			if (d.left > 0 && d.at.y > d.floor) {
				d.speed.y -= 4.5 * dt;
				d.at.addScaledVector(d.speed, dt);
				d.at.y = Math.max(d.floor, d.at.y);
			}
			p.setXYZ(i, d.at.x, d.at.y, d.at.z);
			c.setXYZ(i, d.tint[0] * 0.8, d.tint[1] * 0.8, d.tint[2] * 0.8);
			s.setX(i, d.left > 0 ? d.size * Math.min(1, d.left * 2) : 0);
		});
		for (const a of [p, c, s]) a.needsUpdate = true;
	}
}

class Dart implements Look {
	readonly meshes;
	/** Told where one came down. */
	lands: ((at: Landed) => void) | null = null;
	private readonly thorn = new Mesh(needle(-0.12, [[-0.03, 0.034], [0.05, 0.024]], 0.3, 4), surface({ tint: 0x9cf04a, glow: 0.7, shine: 0.6 }));
	private readonly ball = new Orb(VENOM);
	private readonly bolt = new Orb(VENOM);
	private readonly motes = new Motes();
	private readonly drops = new Drops();
	private readonly ill = new Venom<Target>();
	private readonly flight: Flight;
	private readonly turn = new Quaternion();
	private splash: { at: Vector3; t: number } | null = null;
	private owed = 0;

	constructor(private readonly game: Game) {
		this.thorn.frustumCulled = false;
		this.thorn.visible = false;
		this.flight = new Flight(game, SPEED, ROW.range, WIDE);
		this.meshes = [this.thorn, this.ball.mesh, this.bolt.mesh, this.motes.mesh, this.drops.mesh];
	}

	looses({ hand, way }: Caster): void {
		this.flight.throws(hand, way);
	}

	private drip(at: Vector3, speed: Vector3, size: number): void {
		this.drops.add(at, speed, this.game.ground.ground(at, 0.05, at.y), size);
	}

	private bursts(landed: Landed): void {
		const { at, met, middle, normal } = landed;
		this.splash = { at: middle, t: 0 };
		for (let i = 0; i < 26; i++) this.drip(at, new Vector3(any(), any() + 0.4, any()).multiplyScalar(2.6).addScaledVector(normal, 1.2), 0.016 + Math.random() * 0.03);
		for (let i = 0; i < 14; i++) this.motes.add(at, new Vector3(any(), any(), any()).multiplyScalar(3).add(normal), 0.2 + Math.random() * 0.3, 0.006 + Math.random() * 0.01, VENOM[i % 2], 3);
		this.lands?.(landed);
		if (met && takes(Struck[met.e])) this.ill.add(met.e, Struck[met.e]);
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { hand } = by;
		const { ball, bolt, drops, flight, game, ill, motes, thorn } = this;
		if (flight.now) {
			const { at, gone, way: on } = flight.now;
			const landed = flight.update(dt);
			if (landed) this.bursts(landed);
			else if (dt && gone > 0.5) {
				motes.add(at, new Vector3(any(), any(), any()).addScaledVector(on, 2), 0.25 + Math.random() * 0.3, 0.006 + Math.random() * 0.008, VENOM[1], 1);
				if (Math.random() < 0.6) this.drip(at, on.clone().multiplyScalar(2), 0.012 + Math.random() * 0.012);
			}
		}
		const flies = flight.now;
		const waver = 1 + 0.07 * Math.sin(now * 13) + 0.05 * Math.sin(now * 29);
		ball.at(hand, 0.042 * much * waver);
		// Too much of it for the hand: it runs over.
		if (dt && much > 0.25 && Math.random() < dt * 18 * much) this.drip(hand.clone().add(new Vector3(any() * 0.06, -0.04, any() * 0.06)), NO_WAY, 0.007 + Math.random() * 0.007);
		const held = much > 0.15;
		thorn.visible = !!flies || held;
		if (thorn.visible) {
			thorn.position.copy(flies?.at ?? hand);
			thorn.quaternion.setFromUnitVectors(AHEAD, (flies?.way ?? by.way).clone().normalize()).multiply(this.turn.setFromAxisAngle(AHEAD, now * (flies ? 14 : 2)));
			thorn.scale.setScalar(flies ? 1.5 : 0.75 * much);
		}
		if (flies) bolt.at(flies.at, 0.045, flies.way.clone().multiplyScalar(-Math.min(4.5, flies.gone * 5)));
		else bolt.mesh.visible = false;
		ill.update(dt, works);
		this.owed += dt * DRIPS;
		for (; this.owed >= 1; this.owed--)
			for (const [e, { of }] of ill.all) {
				if (In[e] !== here(game)) continue;
				const { a, b, r } = of.limbs[Math.floor(Math.random() * of.limbs.length)].follow();
				const at = a.clone().lerp(b, Math.random()).add(new Vector3(any(), any(), any()).setLength(r + 0.02));
				if (Math.random() < 0.75) this.drip(at, NO_WAY, 0.02 + Math.random() * 0.022);
				else motes.add(at, new Vector3(any() * 0.3, 0.35 + Math.random() * 0.3, any() * 0.3), 0.5 + Math.random() * 0.4, 0.008 + Math.random() * 0.01, VENOM[1]);
			}
		motes.update(dt, high);
		drops.update(dt, high);
		if (this.splash && (this.splash.t += dt / SPLASHES) >= 1) this.splash = null;
		if (this.splash) return { at: this.splash.at, reach: 6, tint: VENOM[1], much: 1.5 * (1 - this.splash.t) ** 2 };
		if (flies) return { at: flies.at, reach: 6, tint: VENOM[1], much: 0.9 };
		return much > 0 ? { at: hand, reach: 5, tint: VENOM[1], much: (0.15 + 0.7 * much) * waver } : null;
	}

	dispose(): void {
		for (const { geometry, material } of [this.thorn, this.ball.mesh, this.bolt.mesh, this.motes.mesh, this.drops.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

export const venomBolt: Page<Dart> = {
	fills: false,
	least: 1,
	stands: true,
	look: (game) => new Dart(game),
	does: (game, look) => {
		const ill = new Venom<Target>();
		const worths = new Map<number, number>();
		let worth = WORTH;
		look.lands = ({ at, met, way }) => {
			if (!met) return;
			smite(game, met.e, met.on.limb, at, way, worth);
			worths.set(met.e, worth);
			if (takes(Struck[met.e])) ill.add(met.e, Struck[met.e]);
		};
		return {
			looses: ({ power }) => void (worth = WORTH * power),
			update(dt) {
				for (const e of ill.update(dt, works)) {
					const limb = trunk(e);
					if (limb) Struck[e].cut(limb, worths.get(e) ?? WORTH, NO_WAY, true);
				}
			},
		};
	},
};
