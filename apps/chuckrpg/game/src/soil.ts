import { BatchedMesh, PerspectiveCamera, type Material, type WebGLRenderer } from 'three';
import { shape, type Piece } from './valley';

/** Sees nothing: high over all of it, looking up. */
const blind = new PerspectiveCamera();
blind.position.y = 1e6;
blind.lookAt(0, 2e6, 1);
blind.updateMatrixWorld();

/** The pieces of ground about one centre, drawn all at once but for those out of sight. */
class Bed {
	readonly mesh: BatchedMesh;
	private laid = 0;

	constructor(private readonly most: number, n: number, material: Material) {
		this.mesh = new BatchedMesh(most, most * (n + 1) ** 2, most * n * n * 6, material);
		this.mesh.matrixAutoUpdate = false;
		// It is about whoever sees it, and each piece is looked at by itself.
		this.mesh.frustumCulled = false;
	}

	lay(piece: Piece): void {
		const { mesh } = this;
		if (this.laid === this.most) throw new Error('more ground than there is room for');
		const geometry = shape(piece);
		const i = this.laid++;
		if (i < mesh.instanceCount) mesh.setGeometryAt(i, geometry);
		else mesh.setVisibleAt(mesh.addInstance(mesh.addGeometry(geometry)), false);
	}

	/** Shows what has been laid, and nothing that was there before. */
	show(): void {
		for (let i = 0; i < this.mesh.instanceCount; i++) this.mesh.setVisibleAt(i, i < this.laid);
	}

	clear(): void {
		this.laid = 0;
		this.show();
	}
}

/** The ground as it is drawn, and what is laid about a new centre meanwhile. */
export class Soil {
	private readonly beds: [Bed, Bed];

	/** At `most` so many pieces, of `n` cells to a side. */
	constructor(most: number, n: number, material: Material) {
		this.beds = [new Bed(most, n, material), new Bed(most, n, material)];
		this.beds[1].mesh.visible = false;
	}

	/** Both of them, for the scene. */
	get meshes(): BatchedMesh[] {
		return this.beds.map((b) => b.mesh);
	}

	/** Puts a piece with those that are seen. */
	lay(piece: Piece): void {
		const [now, next] = this.beds;
		if (!next.mesh.instanceCount) {
			// Empty, it would be given its room on the card in the middle of play, and its shader made for it alone.
			next.lay(piece);
			next.clear();
		}
		now.lay(piece);
		this.beds[0].show();
	}

	/** Lays a piece where it is not seen until it is `turned` up. */
	spare(piece: Piece): void {
		this.beds[1].lay(piece);
	}

	/** Hands the graphics card what has been laid since, seen or not, rather than in the frame it is first seen in. */
	upload(renderer: WebGLRenderer): void {
		for (const { mesh } of this.beds) {
			const { visible } = mesh;
			mesh.visible = true;
			renderer.render(mesh, blind);
			mesh.visible = visible;
		}
	}

	/** Has the spare ground be what is seen, all in one frame. */
	turn(): void {
		this.beds.reverse();
		const [now, was] = this.beds;
		now.show();
		was.clear();
		[now.mesh.visible, was.mesh.visible] = [true, false];
	}
}
