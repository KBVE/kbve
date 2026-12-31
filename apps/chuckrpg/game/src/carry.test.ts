import { BufferGeometry, MeshBasicMaterial, Object3D, Skeleton, SkinnedMesh, Vector3, type Bone } from 'three';
import { describe, expect, it } from 'vitest';
import { collide, ground, struck } from './room';
import { Piece, cutAt } from './sever';
import { called } from './systems/carry';

/** A forearm cut off at `at`, its hand further along +X. */
function forearm(at: Vector3): Piece {
	const bones = ['lowerarm_l', 'hand_l', 'middle_03_l'].map((name, i) => {
		const b = new Object3D() as Bone;
		b.name = name;
		b.position.copy(at).setX(at.x + i * 0.2);
		return b;
	});
	const body = new SkinnedMesh(new BufferGeometry(), new MeshBasicMaterial());
	body.bind(new Skeleton(bones));
	const bare = { skin: new BufferGeometry(), flesh: new BufferGeometry() };
	return new Piece(body, cutAt('forearm_l', 0), 0, bare, new MeshBasicMaterial(), [new Vector3(), new Vector3()], { collide, ground, struck });
}

describe('a piece that is carried', () => {
	it('is named for what it is of', () => {
		expect(called(forearm(new Vector3(0, 1, 0)))).toBe('forearm');
	});

	it('does not fall, and is where it is carried', () => {
		const piece = forearm(new Vector3(0, 1, 0));
		piece.carried = new Vector3(0, 1.4, 0);
		for (let i = 0; i < 60; i++) piece.update(1 / 60);
		expect(piece.figure.position.y).toBeCloseTo(1);
		expect(piece.end.y).toBe(1.4);
	});

	it('flies the way it is thrown from where it was let go, as long as it was', () => {
		const piece = forearm(new Vector3(0, 1, 0));
		const long = piece.ends[0].distanceTo(piece.ends[1]);
		piece.carried = new Vector3();
		piece.figure.position.set(0.3, 1.5, 0);
		piece.figure.quaternion.setFromUnitVectors(new Vector3(1, 0, 0), new Vector3(0, 1, 0));
		piece.release([new Vector3(0, 1, -5), new Vector3(0, 1, -5)]);
		expect(piece.ends[1].y).toBeGreaterThan(1.5 + long * 0.9);
		for (let i = 0; i < 6; i++) piece.update(1 / 60);
		expect(piece.end.z).toBeLessThan(-0.3);
		expect(piece.ends[0].distanceTo(piece.ends[1])).toBeCloseTo(long, 2);
		for (let i = 0; i < 600; i++) piece.update(1 / 60);
		expect(piece.still).toBe(true);
	});
});
