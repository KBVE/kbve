import { Mesh, Vector3, type Object3D, type ShaderMaterial } from 'three';
import { flame } from './fire';
import type { Limb } from './limbs';
import type { Target } from './target';

/** How often fire bites, in seconds, and what it takes of a limb each time. */
export const TICK = 0.5;
export const BITE = 0.35;
/** How long it takes to catch and to go out, in seconds. */
const EASES = 0.35;

/** Where fire was brought to a body: along the line from `a` to `b`, coming the way of `from`. */
export interface Sear {
	a: Vector3;
	b: Vector3;
	from: Vector3;
}

interface Fire {
	left: number;
	/** For how much longer it bites of itself, in seconds. */
	hot: number;
	next: number;
	since: number;
	limb: Limb;
	mesh: Mesh;
	bites: number;
	/** That place as the bone has it. Without one it is the whole limb that burns. */
	on: { bone: Object3D; sear: Sear } | null;
}

/** Everyone who is on fire. */
export class Burning {
	readonly all = new Map<Target, Fire>();
	private readonly shape = flame();
	/** Told each time fire bites, how many times it has. */
	sears: ((of: Target, limb: Limb, bites: number, sear: Sear | null) => void) | null = null;

	constructor(
		private readonly world: Object3D,
		private readonly look: ShaderMaterial,
	) {}

	/** Sets one alight at a limb, for at least `long` seconds, and chars them at `sear`. What only `smoulders` takes nothing from them itself. */
	kindle(of: Target, limb: Limb, long: number, sear?: Sear, smoulders = false): void {
		const hot = smoulders ? 0 : long;
		const on = sear ? { bone: limb.bone, sear: { a: limb.bone.worldToLocal(sear.a.clone()), b: limb.bone.worldToLocal(sear.b.clone()), from: limb.bone.worldToLocal(sear.a.clone().add(sear.from)) } } : null;
		this.sears?.(of, limb, 0, sear ?? null);
		const was = this.all.get(of);
		if (was) return void Object.assign(was, { left: Math.max(was.left, long), hot: Math.max(was.hot, hot), limb, bites: 0, on });
		const mesh = new Mesh(this.shape, this.look);
		mesh.frustumCulled = false;
		// They may be out in the valley, which is a scene of its own.
		(of.figure.parent ?? this.world).add(mesh);
		this.all.set(of, { left: long, hot, next: TICK, since: 0, limb, mesh, bites: 0, on });
	}

	/** Has the fire on one go out. */
	quench(of: Target): void {
		const fire = this.all.get(of);
		if (fire) fire.left = Math.min(fire.left, EASES);
	}

	/** Where it was brought to them, as they are by this time. */
	private place({ on }: Fire): Sear | null {
		if (!on) return null;
		const [a, b, from] = [on.sear.a, on.sear.b, on.sear.from].map((p) => on.bone.localToWorld(p.clone()));
		return { a, b, from: from.sub(a).normalize() };
	}

	/** Burns all for a while; `here` says who is still about. */
	update(dt: number, here: (of: Target) => boolean): void {
		for (const [of, fire] of this.all) {
			fire.left -= dt;
			fire.hot -= dt;
			fire.next -= dt;
			fire.since += dt;
			if (fire.left <= 0 || !here(of)) {
				fire.mesh.removeFromParent();
				this.all.delete(of);
				continue;
			}
			// What is ruined has nothing more to lose, and fire takes nothing off.
			if (!of.limbs.includes(fire.limb) || fire.limb.health <= 0) fire.limb = of.limbs.find((l) => /chest|hips|body/.test(l.name) && l.health > 0) ?? of.limbs.find((l) => l.health > 0) ?? fire.limb;
			if (fire.next <= 0) {
				fire.next += TICK;
				this.sears?.(of, fire.limb, ++fire.bites, this.place(fire));
				if (fire.hot > 0 && !of.fallen && fire.limb.health > 0) of.cut(fire.limb, BITE, of.middle.clone().setScalar(0));
			}
			const { a, b, r } = fire.limb.follow();
			const size = (0.55 + r * 2) * Math.min(1, fire.since / EASES, fire.left / EASES);
			fire.mesh.scale.setScalar(Math.max(1e-3, size));
			fire.mesh.position.lerpVectors(a, b, 0.5).y -= 0.22 * size;
		}
	}
}
