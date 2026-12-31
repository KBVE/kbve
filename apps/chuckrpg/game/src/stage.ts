import { Frustum, Matrix4, PerspectiveCamera, Scene, WebGLRenderer, WebGLRenderTarget, type Vector3 } from 'three';
import { Outline } from './outline';
import { Passing } from './passing';
import { Place } from './place';
import type { Portal } from './portal';
import { LINES, scene as shared } from './psx';
import { Shade } from './shade';
import type { Light } from './shadow';
import { Land } from './resting';
import { holding } from './swift';

/** How much the room's lens takes in, top to bottom, in degrees. Wider, what is far looks tiny and what is near swells. */
export const FOV = 55;
/** The hands' own lens: the same as the room's, so a hand on a thing is as large as the thing. */
const HAND_FOV = FOV;

/** What is drawn, and in what order: the room, then the hands over it. */
export class Stage {
	readonly renderer: WebGLRenderer;
	readonly world = new Scene();
	readonly camera = new PerspectiveCamera(FOV, 1, 0.05, 40);
	readonly near = new Scene();
	readonly lens = new PerspectiveCamera(HAND_FOV, 1, 0.02, 4);
	/** The hands' lens magnifies, so a point of theirs is this much further from the middle of the room's view. */
	readonly spread = Math.tan((this.camera.fov * Math.PI) / 360) / Math.tan((HAND_FOV * Math.PI) / 360);
	readonly shade: Shade;
	/** The dungeon, and where the player is. */
	readonly home: Place;
	private place: Place;
	/** A portal, where it leads, and the one there. */
	through: { from: Portal; to: Portal; place: Place } | null = null;
	private readonly there = new PerspectiveCamera(FOV, 1, 0.05, 40);
	readonly view = new WebGLRenderTarget(1, 1, { depthBuffer: false });
	readonly outline: Outline;
	private readonly passing = new Passing();
	/** Draws over the picture, and what draws over all else. */
	under: ((renderer: WebGLRenderer) => void) | null = null;
	over: ((renderer: WebGLRenderer) => void) | null = null;

	constructor(readonly canvas: HTMLCanvasElement) {
		this.renderer = new WebGLRenderer({ canvas, antialias: true, alpha: false });
		this.renderer.autoClear = false;
		this.renderer.info.autoReset = false;
		this.camera.rotation.order = 'YXZ';
		this.shade = new Shade(this.renderer, this.world, this.camera);
		this.home = this.place = new Place(this.world, this.renderer);
		shared.uBeyond.value = this.view.texture;
		this.outline = new Outline(this.renderer, this.world, this.camera);
		addEventListener('resize', () => this.fit());
		this.fit();
	}

	private fit(): void {
		// Every pixel covers the same whole number of the screen's, or some come out fatter and lines ripple.
		const scale = Math.max(1, Math.round((innerHeight * devicePixelRatio) / LINES));
		const width = Math.ceil((innerWidth * devicePixelRatio) / scale);
		const height = Math.ceil((innerHeight * devicePixelRatio) / scale);
		this.renderer.setSize(width, height, false);
		this.canvas.style.width = `${(width * scale) / devicePixelRatio}px`;
		this.canvas.style.height = `${(height * scale) / devicePixelRatio}px`;
		this.shade.size(width, height);
		this.view.setSize(width, height);
		for (const c of [this.camera, this.lens]) {
			c.aspect = width / height;
			c.updateProjectionMatrix();
		}
	}

	/** What the player is in. */
	get scene(): Scene {
		return this.place.scene;
	}

	/** Has another place drawn, or the dungeon again. Who goes there through a doorway sees the light on their hands change by and by; `map` says where what was by the one side would be by the other. */
	show(place = this.home, map?: (at: Vector3) => Vector3): void {
		if (map) this.passing.begin(map, this.camera.position);
		this.place = place;
		this.camera.far = place.far;
		this.camera.updateProjectionMatrix();
		place.use();
	}

	/** Draws what is seen through a portal, if that is in view. */
	private peer(): void {
		const { camera, there, through } = this;
		if (!through) return;
		const { from, to, place } = through;
		from.mesh.updateMatrixWorld();
		if (!from.mesh.visible || !new Frustum().setFromProjectionMatrix(new Matrix4().multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse)).intersectsObject(from.mesh)) return;
		there.far = place.far;
		from.look(camera, to, there);
		place.use();
		// It would stand before its own view.
		const was = to.mesh.visible;
		to.mesh.visible = false;
		this.paint(place, there, this.view, place.dims);
		to.mesh.visible = was;
		this.place.use();
	}

	/** Draws a place from anywhere, without the player or what they hold. It must have been made ready for that. */
	survey(place: Place, camera: PerspectiveCamera): void {
		this.renderer.info.reset();
		[camera.aspect, camera.far] = [this.camera.aspect, place.far];
		camera.updateProjectionMatrix();
		camera.updateMatrixWorld();
		place.lit = [];
		place.use();
		this.paint(place, camera, null);
		this.place.use();
	}

	private paint(place: Place, camera: PerspectiveCamera, on: WebGLRenderTarget | null, dims = true): void {
		const { scene } = place;
		// Once for all the pictures of it that follow.
		scene.updateMatrixWorld();
		scene.matrixWorldAutoUpdate = false;
		place.shade();
		this.renderer.setClearColor(0x060705);
		this.renderer.clear();
		holding(() => this.shade.render(scene, camera, on, dims));
		scene.matrixWorldAutoUpdate = true;
		if (scene instanceof Land) scene.drawn();
	}

	/** `lit` is the torches as the lamps have them, nearest first. */
	draw(lit: Light[]): void {
		this.renderer.info.reset();
		this.place.lit = lit;
		this.peer();
		this.paint(this.place, this.camera, null);
		if (this.place === this.home) this.outline.render(this.shade.depth);
		this.renderer.clearDepth();
		this.passing.draw(this.camera.position, () => this.renderer.render(this.near, this.lens));
		this.under?.(this.renderer);
		this.over?.(this.renderer);
	}
}
