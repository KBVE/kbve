import { PerspectiveCamera, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { BARROWS } from './valley';
import { View, toured } from './view';

it('has what is ahead and what reaches in from the side, and not what is behind', () => {
	const camera = new PerspectiveCamera(70, 1, 0.1, 100);
	camera.position.set(5, 1, 5);
	camera.updateMatrixWorld();
	const view = new View(camera);
	view.look();
	expect(view.has(new Vector3(5, 1, -5), 0.5)).toBe(true);
	expect(view.has(new Vector3(5, 1, 15), 1.5)).toBe(false);
	expect(view.has(new Vector3(14, 1, -5), 0.5)).toBe(false);
	expect(view.has(new Vector3(14, 1, -5), 3)).toBe(true);
	camera.rotation.y = Math.PI;
	camera.updateMatrixWorld();
	view.look();
	expect(view.has(new Vector3(5, 1, 15), 1.5)).toBe(true);
	expect(view.has(new Vector3(5, 1, -5), 0.5)).toBe(false);
	view.look(true);
	expect(view.has(new Vector3(5, 1, -5), 0.5)).toBe(true);
});

it('keeps the valley whole before the game, and by the door of a barrow, from which it is seen as it was left', () => {
	const [{ x, z }] = BARROWS;
	expect(toured({ awake: false, feet: { x: 0, z: 0 } })).toBe(true);
	expect(toured({ awake: true, feet: { x: x - 3, z } })).toBe(true);
	expect(toured({ awake: true, feet: { x: 0, z: 0 } })).toBe(false);
});
