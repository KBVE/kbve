import { Group, Matrix4, Object3D } from 'three';
import { expect, it } from 'vitest';
import { alone, Land, settles, show } from './resting';

function figure() {
	const [root, bone] = [new Group(), new Object3D()];
	bone.position.y = 1;
	return Object.assign(root.add(bone), { bone });
}
const at = (f: ReturnType<typeof figure>) => f.bone.matrixWorld.elements.slice(12, 15);

it('leaves the bones of who is out of sight and far off alone, and has them right as soon as that is over', () => {
	const land = new Land();
	const [seen, near, far, back] = [figure(), figure(), figure(), figure()];
	const shadow = new Object3D();
	land.add(seen, near, far, back);
	land.updateMatrixWorld();
	show(seen, true, true);
	show(near, false, false);
	show(far, false, true, shadow);
	show(back, false, true);
	for (const f of land.children) f.position.x = 5;
	land.updateMatrixWorld();
	expect([seen, near, far, back].map((f) => at(f)[0])).toEqual([5, 5, 0, 0]);
	expect(shadow.visible, 'it would stay behind').toBe(false);
	show(far, false, false, shadow);
	show(back, true, true);
	land.updateMatrixWorld();
	expect([far, back].map((f) => at(f)[0])).toEqual([5, 5]);
	expect(shadow.visible).toBe(true);
});

it('still moves the bones of who is only hidden, as a shadow is thrown by them', () => {
	const land = new Land();
	const player = figure();
	player.visible = false;
	land.add(player);
	player.position.x = 5;
	land.updateMatrixWorld();
	expect(at(player)).toEqual([5, 1, 0]);
});

it('has a matrix that was set by hand count', () => {
	const land = new Land();
	const sword = figure();
	sword.matrixAutoUpdate = false;
	land.add(sword);
	land.updateMatrixWorld();
	sword.matrix.copy(new Matrix4().makeTranslation(5, 0, 0));
	land.updateMatrixWorld();
	expect(at(sword)).toEqual([5, 1, 0]);
});

it('leaves out what sees to its own parts, unless all are asked for', () => {
	const land = new Land();
	const bee = alone(figure());
	land.add(bee);
	bee.position.x = 5;
	land.updateMatrixWorld();
	expect(at(bee)).toEqual([0, 0, 0]);
	land.updateMatrixWorld(true);
	expect(at(bee)).toEqual([5, 1, 0]);
});

it('works out what settles once for its shadows and its picture, and again the frame after', () => {
	const land = new Land();
	const [horse, man, late] = [settles(figure()), figure(), settles(figure())];
	land.add(horse, man);
	for (const x of [3, 7]) {
		for (const f of [horse, man]) f.position.x = x;
		land.settle();
		for (const f of [horse, man]) f.position.x = x + 1;
		if (x === 7) land.add(late);
		late.position.x = 2;
		land.updateMatrixWorld();
		expect([horse, man].map((f) => at(f)[0])).toEqual([x, x + 1]);
		land.drawn();
	}
	expect(at(late), 'it came after the shadows').toEqual([2, 1, 0]);
	land.updateMatrixWorld();
	expect(at(horse)[0], 'a picture without shadows before it').toBe(8);
});

it('works out nothing twice once the last has moved, and all of it again the frame after', () => {
	const land = new Land();
	const man = figure();
	land.add(man);
	for (const x of [3, 7]) {
		man.position.x = x;
		land.settle(true);
		man.position.x = x + 1;
		land.updateMatrixWorld();
		expect(at(man)[0]).toBe(x);
		land.drawn();
	}
	land.updateMatrixWorld();
	expect(at(man)[0]).toBe(8);
});
