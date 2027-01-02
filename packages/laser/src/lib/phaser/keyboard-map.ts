import Phaser from 'phaser';

export interface KeyboardMap<K extends string> {
	cursors: Phaser.Types.Input.Keyboard.CursorKeys;
	keys: Record<K, Phaser.Input.Keyboard.Key>;
}

export function setupKeyboardMap<K extends string>(
	scene: Phaser.Scene,
	spec: Record<K, number>,
): KeyboardMap<K> | null {
	const kb = scene.input.keyboard;
	if (!kb) return null;
	const cursors = kb.createCursorKeys();
	const keys = {} as Record<K, Phaser.Input.Keyboard.Key>;
	for (const name of Object.keys(spec) as K[]) {
		keys[name] = kb.addKey(spec[name], false);
	}
	return { cursors, keys };
}
