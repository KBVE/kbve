import Phaser from 'phaser';

export class GameObjectPool<
	T extends Phaser.GameObjects.GameObject &
		Phaser.GameObjects.Components.Visible,
> {
	private idle: T[] = [];

	constructor(private readonly make: () => T) {}

	acquire(): T {
		const o = this.idle.pop() ?? this.make();
		o.setActive(true).setVisible(true);
		return o;
	}

	release(o: T): void {
		o.setActive(false).setVisible(false);
		this.idle.push(o);
	}
}
