import Phaser from 'phaser';
import { PARALLAX_LAYERS, PARALLAX_DIMENSIONS } from '../sprites';

interface ParallaxLayer {
	key: string;
	speedFactor: number;
	tileSprite: Phaser.GameObjects.TileSprite;
}

export class ParallaxBackground {
	private scene: Phaser.Scene;
	private layers: ParallaxLayer[] = [];

	constructor(scene: Phaser.Scene) {
		this.scene = scene;
	}

	static preload(scene: Phaser.Scene): void {
		for (const layer of PARALLAX_LAYERS) {
			scene.load.image(layer.key, layer.path);
		}
	}

	create(): void {
		const screenWidth = this.scene.scale.width;
		const screenHeight = this.scene.scale.height;

		for (let i = 0; i < PARALLAX_LAYERS.length; i++) {
			const layerConfig = PARALLAX_LAYERS[i];

			const tileSprite = this.scene.add.tileSprite(
				0,
				0,
				screenWidth,
				screenHeight,
				layerConfig.key,
			);

			tileSprite.setOrigin(0, 0);
			tileSprite.setDepth(-100 + i);
			tileSprite.setScrollFactor(0);

			const scaleY = screenHeight / PARALLAX_DIMENSIONS.height;
			tileSprite.setTileScale(scaleY, scaleY);

			this.layers.push({
				key: layerConfig.key,
				speedFactor: layerConfig.speedFactor,
				tileSprite,
			});
		}
	}

	update(cameraScrollX: number): void {
		for (const layer of this.layers) {
			layer.tileSprite.tilePositionX = cameraScrollX * layer.speedFactor;
		}
	}

	resize(): void {
		const screenWidth = this.scene.scale.width;
		const screenHeight = this.scene.scale.height;

		const scaleY = screenHeight / PARALLAX_DIMENSIONS.height;

		for (const layer of this.layers) {
			layer.tileSprite.setSize(screenWidth, screenHeight);
			layer.tileSprite.setTileScale(scaleY, scaleY);
		}
	}

	destroy(): void {
		for (const layer of this.layers) {
			layer.tileSprite.destroy();
		}
		this.layers = [];
	}
}
