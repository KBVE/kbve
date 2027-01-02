import { useMemo } from 'react';
import Phaser from 'phaser';
import { type LaserGameConfig } from '@kbve/laser';
import { PhaserGame } from '@kbve/laser/phaser';
import { SolitaireScene } from './SolitaireScene';
import { BASE_HEIGHT, BASE_WIDTH, COLORS } from './config';

export default function ReactSolitaireApp() {
	const config = useMemo<LaserGameConfig>(
		() => ({
			width: BASE_WIDTH,
			height: BASE_HEIGHT,
			scenes: [SolitaireScene],
			backgroundColor: `#${COLORS.background.toString(16).padStart(6, '0')}`,
			scale: {
				mode: Phaser.Scale.FIT,
				autoCenter: Phaser.Scale.CENTER_BOTH,
				width: BASE_WIDTH,
				height: BASE_HEIGHT,
			},
			input: {
				keyboard: {
					target: window,
					capture: [
						Phaser.Input.Keyboard.KeyCodes.N,
						Phaser.Input.Keyboard.KeyCodes.Z,
					],
				},
			},
			render: {
				antialias: true,
				pixelArt: false,
			},
		}),
		[],
	);

	return (
		<PhaserGame config={config} style={{ width: '100%', height: '100%' }} />
	);
}
