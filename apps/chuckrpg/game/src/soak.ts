import { Vector3, type Material, type Mesh, type WebGLRenderer } from 'three';
import { Coat, volume, type Brush } from './blood';

/** Bones lying about `at`, within `wide` of it, in metres. Its mesh has a name that is always the same. */
export interface Pile {
	mesh: Mesh;
	at: Vector3;
	wide: number;
}

/** How many piles keep blood on them. Past it, the first goes. */
const MOST = 40;
/** How much of what lands among bones stays on them and not on the floor. */
const SHARE = 0.4;
/** How many splashes are painted a frame, for each draws a pile several times. */
const PAINTS = 2;

/** The blood on bones that lie about, kept by the pile's name, so that it outlasts the mesh. */
export class Soaked {
	private readonly worn = new Map<string, { coat: Coat; look: Material; at: Vector3 }>();
	private readonly due: { coat: Coat; mesh: Mesh; brush: Brush }[] = [];

	constructor(
		private readonly dress: (coat: Coat) => Material,
		private readonly lying: (at: Vector3) => Pile[],
	) {}

	look(name: string): Material | undefined {
		return this.worn.get(name)?.look;
	}

	/** Blood comes down at `at`, flying `way`, in a splash `size` to each side. Gives what share of it bones caught. */
	land(at: Vector3, way: Vector3, size: number): number {
		const on = this.lying(at).filter((p) => Math.hypot(p.at.x - at.x, p.at.z - at.z) < p.wide + size * 0.5);
		// From above too, or what flies low would only mark their sides.
		const from = way.clone().normalize().add(new Vector3(0, -1, 0)).normalize();
		for (const { mesh, at: middle } of on) {
			const { coat, look } = this.on(mesh.name, middle);
			mesh.material = look;
			this.due.push({ coat, mesh, brush: { at: at.clone(), along: new Vector3(size * 0.3, 0, 0), size, drip: 0, flecks: size * 1.8, from, holds: (volume(size) * SHARE) / on.length } });
		}
		return on.length ? SHARE : 0;
	}

	private on(name: string, at: Vector3): { coat: Coat; look: Material } {
		let one = this.worn.get(name);
		if (!one) {
			const coat = new Coat();
			one = { coat, look: this.dress(coat), at: at.clone() };
			this.worn.set(name, one);
			if (this.worn.size > MOST) this.forget(this.worn.keys().next().value!);
		}
		return one;
	}

	update(renderer: WebGLRenderer): void {
		for (const { coat, mesh, brush } of this.due.splice(0, PAINTS)) if (mesh.parent) coat.paint(renderer, mesh, brush);
	}

	/** Those with blood on them within `reach` of `to`, nearest first. */
	near(to: Vector3, reach: number): { coat: Coat; at: Vector3 }[] {
		return [...this.worn.values()].filter(({ coat, at }) => coat.load > 0 && at.distanceTo(to) < reach).sort((a, b) => a.at.distanceTo(to) - b.at.distanceTo(to));
	}

	/** Has `onto` wear what is on a pile from now on. */
	pass(name: string, onto: Coat): void {
		const one = this.worn.get(name);
		if (one) onto.become(one.coat);
		this.forget(name);
	}

	forget(name: string): void {
		const one = this.worn.get(name);
		if (!one) return;
		this.worn.delete(name);
		for (let i = this.due.length - 1; i >= 0; i--) if (this.due[i].coat === one.coat) this.due.splice(i, 1);
		one.coat.dispose();
		one.look.dispose();
	}
}
