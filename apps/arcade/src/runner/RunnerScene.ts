import Phaser from 'phaser';
import {
	createGameWorld,
	createPlayerEntity,
	createPlatformEntity,
	createEnemyEntity,
	destroyEntity,
	getPlatforms,
	getEnemies,
	getComponents,
	EnemyType,
	type GameWorld,
} from './ecs';
import { GAME_CONFIG, COLORS } from './config';
import {
	KNIGHT_FRAME,
	KNIGHT_HITBOX,
	KNIGHT_SWORD_HITBOX,
	KNIGHT_ANIMATIONS,
	KNIGHT_SCALE,
} from './sprites';
import { Knight, KnightState } from './entities/Knight';
import { InputSystem } from './systems/InputSystem';
import { AISystem, AIBehavior } from './systems/AISystem';
import { ParallaxBackground } from './systems/ParallaxBackground';
import { RapierPhysicsSystem } from './systems/RapierPhysicsSystem';

const GROUND_TILE_WIDTH = 80;
const GROUND_TILE_HEIGHT = 50;

export class RunnerScene extends Phaser.Scene {
	private world!: GameWorld;

	private playerKnight!: Knight;
	private allyKnights: Knight[] = [];

	private inputSystem!: InputSystem;
	private aiSystem!: AISystem;
	private parallax!: ParallaxBackground;
	private rapierPhysics!: RapierPhysicsSystem;

	private platformSprites: Map<number, Phaser.GameObjects.Rectangle> =
		new Map();
	private enemySprites: Map<number, Phaser.GameObjects.Rectangle> = new Map();

	private enemySpawnTimer!: Phaser.Time.TimerEvent;
	private allySpawnTimer!: Phaser.Time.TimerEvent;

	private score: number = 0;
	private scoreText!: Phaser.GameObjects.Text;
	private isGameOver: boolean = false;

	private groundTileSprites: Map<number, Phaser.GameObjects.Rectangle> =
		new Map();

	private grappleLine!: Phaser.GameObjects.Line;

	private debugGraphics!: Phaser.GameObjects.Graphics;
	private debugEnabled: boolean = false;

	private groundBreakX: number = 0;

	private worldExtentX: number = 0;

	private get width(): number {
		return this.scale.width;
	}

	private get height(): number {
		return this.scale.height;
	}

	private get groundY(): number {
		return this.height - GAME_CONFIG.groundOffset;
	}

	constructor() {
		super({ key: 'RunnerScene' });
	}

	preload() {
		Object.values(KNIGHT_ANIMATIONS).forEach((anim) => {
			this.load.spritesheet(anim.key, anim.path, {
				frameWidth: KNIGHT_FRAME.width,
				frameHeight: KNIGHT_FRAME.height,
			});
		});

		ParallaxBackground.preload(this);
	}

	async create() {
		this.groundTileSprites.clear();
		this.platformSprites.clear();
		this.enemySprites.clear();
		this.allyKnights = [];

		this.parallax = new ParallaxBackground(this);
		this.parallax.create();

		this.createAnimations();
		this.initWorld();
		this.createGround();
		this.createPlayer();
		this.createGrappleLine();
		this.createDebugGraphics();
		this.setupSystems();
		this.setupSpawners();
		this.createUI();
		this.setupCamera();

		await this.initializeRapierPhysics();

		this.scale.on('resize', this.handleResize, this);
	}

	private async initializeRapierPhysics(): Promise<void> {
		this.rapierPhysics = new RapierPhysicsSystem(this, this.world);
		await this.rapierPhysics.initialize();

		this.rapierPhysics.syncPlatformsFromECS();

		const hitbox = this.playerKnight.currentHitbox;
		const hitboxYOffset = this.playerKnight.hitboxYOffset;
		this.rapierPhysics.createCharacterBody(
			this.playerKnight.eid,
			this.playerKnight.x,
			this.playerKnight.y + hitboxYOffset,
			hitbox.width,
			hitbox.height,
		);

		this.rapierPhysics.createGround(this.groundY, this.groundBreakX);

		console.log(
			'[RunnerScene] Rapier physics initialized with',
			this.groundTileSprites.size,
			'ground tiles',
		);
	}

	private setupCamera() {
		this.cameras.main.setBounds(0, 0, Number.MAX_SAFE_INTEGER, this.height);
		this.cameras.main.startFollow(
			this.playerKnight.sprite!,
			true,
			0.1,
			0.1,
		);
		this.cameras.main.setFollowOffset(-this.width * 0.3, 0);
	}

	private createAnimations() {
		Object.values(KNIGHT_ANIMATIONS).forEach((anim) => {
			if (!this.anims.exists(anim.key)) {
				this.anims.create({
					key: anim.key,
					frames: this.anims.generateFrameNumbers(anim.key, {
						start: 0,
						end: anim.frames - 1,
					}),
					frameRate: anim.frameRate,
					repeat: anim.repeat,
				});
			}
		});
	}

	private createGrappleLine() {
		this.grappleLine = this.add.line(0, 0, 0, 0, 0, 0, COLORS.grappleLine);
		this.grappleLine.setLineWidth(3);
		this.grappleLine.setVisible(false);
		this.grappleLine.setDepth(10);
	}

	private createDebugGraphics() {
		this.debugGraphics = this.add.graphics();
		this.debugGraphics.setDepth(1000);
	}

	private handleResize(gameSize: Phaser.Structs.Size) {
		const width = gameSize.width;
		const { Position } = getComponents(this.world);
		const newTileY = this.groundY + GROUND_TILE_HEIGHT / 2;

		this.parallax.resize();

		for (const [eid, sprite] of this.groundTileSprites) {
			Position.y[eid] = newTileY;
			sprite.setPosition(sprite.x, newTileY);
		}

		let rightmostX = 0;
		for (const [eid] of this.groundTileSprites) {
			const tileX = Position.x[eid];
			if (tileX > rightmostX) rightmostX = tileX;
		}

		const tilesNeeded = Math.ceil(width / GROUND_TILE_WIDTH) + 2;
		while (rightmostX < tilesNeeded * GROUND_TILE_WIDTH) {
			rightmostX += GROUND_TILE_WIDTH;
			this.spawnGroundTileAt(rightmostX);
		}

		this.scoreText.setPosition(16, 16);

	}

	private initWorld() {
		this.world = createGameWorld();
	}

	private createGround() {
		const tilesNeeded = Math.ceil(this.width / GROUND_TILE_WIDTH) + 2;

		for (let i = 0; i < tilesNeeded; i++) {
			this.spawnGroundTileAt(
				i * GROUND_TILE_WIDTH + GROUND_TILE_WIDTH / 2,
			);
		}
	}

	private spawnGroundTileAt(x: number) {
		const tileY = this.groundY + GROUND_TILE_HEIGHT / 2;

		const eid = createPlatformEntity(
			this.world,
			x,
			tileY,
			GROUND_TILE_WIDTH,
			GROUND_TILE_HEIGHT,
			true,
		);

		const sprite = this.add.rectangle(
			x,
			tileY,
			GROUND_TILE_WIDTH - 2,
			GROUND_TILE_HEIGHT,
			COLORS.ground,
		);

		this.groundTileSprites.set(eid, sprite);
		return eid;
	}

	private createPlayer() {
		const playerGroundedY = this.groundY - KNIGHT_HITBOX.height / 2;
		const startX = this.width / 2;

		const eid = createPlayerEntity(
			this.world,
			startX,
			playerGroundedY,
			GAME_CONFIG.jumpForce,
		);

		this.playerKnight = new Knight(this.world, eid, true);
		this.playerKnight.setState(KnightState.GROUNDED);

		this.playerKnight.sprite = this.add.sprite(
			startX,
			playerGroundedY,
			KNIGHT_ANIMATIONS.idle.key,
		);
		this.playerKnight.sprite.setScale(KNIGHT_SCALE);
		this.playerKnight.sprite.setDepth(5);
		this.playerKnight.sprite.play(KNIGHT_ANIMATIONS.idle.key);
		this.playerKnight.sprite.setOrigin(0.5, 0.5);

		this.playerKnight.sprite.on(
			'animationcomplete',
			(anim: Phaser.Animations.Animation) => {
				if (
					anim.key === KNIGHT_ANIMATIONS.attack1.key ||
					anim.key === KNIGHT_ANIMATIONS.attack2.key ||
					anim.key === KNIGHT_ANIMATIONS.attackCombo.key
				) {
					this.playerKnight.onAttackComplete();
				} else if (anim.key === KNIGHT_ANIMATIONS.roll.key) {
					this.playerKnight.onRollComplete();
				} else if (anim.key === KNIGHT_ANIMATIONS.turnAround.key) {
					this.playerKnight.onTurnComplete();
				}
			},
		);

	}

	private setupSystems() {
		this.inputSystem = new InputSystem(this);
		this.inputSystem.setup();

		this.inputSystem.setGrappleCallback(() => this.releaseGrapple());

		this.inputSystem.setRestartCallback(() => this.restartGame());

		this.aiSystem = new AISystem(this.world);
	}

	private setupSpawners() {
		this.worldExtentX = this.width;

		for (
			let x = this.width * 0.6;
			x < this.width + 400;
			x += Phaser.Math.Between(150, 300)
		) {
			this.spawnPlatformAt(x);
		}

		this.enemySpawnTimer = this.time.addEvent({
			delay: GAME_CONFIG.spawnInterval * 2,
			callback: this.spawnEnemy,
			callbackScope: this,
			loop: true,
		});

		this.spawnAllyKnight();

		this.allySpawnTimer = this.time.addEvent({
			delay: 20000,
			callback: this.spawnAllyKnight,
			callbackScope: this,
			loop: true,
		});
	}

	private createUI() {
		this.scoreText = this.add
			.text(16, 16, 'Score: 0', {
				fontSize: '28px',
				color: COLORS.scoreText,
				fontStyle: 'bold',
			})
			.setScrollFactor(0)
			.setDepth(100);

		this.add
			.text(
				16,
				this.height - 35,
				'WASD/Arrows: Move | Click Platform: Grapple',
				{
					fontSize: '14px',
					color: COLORS.hintText,
				},
			)
			.setScrollFactor(0)
			.setDepth(100);
	}

	private tryGrapple(clickX: number, clickY: number): boolean {
		if (this.isGameOver) return false;

		const platformEid = this.findPlatformAtPoint(clickX, clickY);
		if (platformEid !== null) {
			const success = this.playerKnight.startGrapple(
				clickX,
				clickY,
				platformEid,
			);
			if (success) {
				this.grappleLine.setVisible(true);
				return true;
			}
		}

		if (this.playerKnight.isGrounded && !this.playerKnight.isAttacking) {
			this.playerKnight.processCommands(
				{ ...this.inputSystem.getCommands(), jump: true },
				0,
			);
		}

		return false;
	}

	private releaseGrapple() {
		if (this.playerKnight.grapple.active) {
			this.playerKnight.releaseGrapple();
			this.grappleLine.setVisible(false);
		}
	}

	private findPlatformAtPoint(x: number, y: number): number | null {
		const { Position, Platform } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		for (const eid of platforms) {
			const platX = Position.x[eid];
			const platY = Position.y[eid];
			const platW = Platform.width[eid];
			const platH = Platform.height[eid];

			const padding = 20;
			if (
				x >= platX - platW / 2 - padding &&
				x <= platX + platW / 2 + padding &&
				y >= platY - platH / 2 - padding &&
				y <= platY + platH / 2 + padding
			) {
				return eid;
			}
		}
		return null;
	}

	private spawnAllyKnight() {
		if (this.isGameOver) return;
		if (this.allyKnights.length >= 3) return;

		const playerGroundedY = this.groundY - KNIGHT_HITBOX.height / 2;
		const spawnX = this.playerKnight.x - 150;

		if (spawnX < this.groundBreakX + 50) return;

		const eid = createPlayerEntity(
			this.world,
			spawnX,
			playerGroundedY,
			GAME_CONFIG.jumpForce,
		);

		const ally = new Knight(this.world, eid, false);
		ally.setState(KnightState.GROUNDED);

		ally.sprite = this.add.sprite(
			spawnX,
			playerGroundedY,
			KNIGHT_ANIMATIONS.idle.key,
		);
		ally.sprite.setScale(KNIGHT_SCALE);
		ally.sprite.setDepth(4);
		ally.sprite.play(KNIGHT_ANIMATIONS.idle.key);
		ally.sprite.setOrigin(0.5, 0.5);
		ally.sprite.setTint(0x88ccff);

		ally.sprite.on(
			'animationcomplete',
			(anim: Phaser.Animations.Animation) => {
				if (
					anim.key === KNIGHT_ANIMATIONS.attack1.key ||
					anim.key === KNIGHT_ANIMATIONS.attack2.key ||
					anim.key === KNIGHT_ANIMATIONS.attackCombo.key
				) {
					ally.onAttackComplete();
				} else if (anim.key === KNIGHT_ANIMATIONS.roll.key) {
					ally.onRollComplete();
				} else if (anim.key === KNIGHT_ANIMATIONS.turnAround.key) {
					ally.onTurnComplete();
				}
			},
		);

		this.aiSystem.registerKnight(ally, {
			behavior: AIBehavior.FOLLOW_PLAYER,
			followDistance: 80 + this.allyKnights.length * 40,
			attackRange: 120,
		});

		this.allyKnights.push(ally);
	}

	private spawnPlatformAt(x: number) {
		if (this.isGameOver) return;

		const { Position } = getComponents(this.world);
		const width = Phaser.Math.Between(100, 200);
		const height = 24;
		const minY = this.height * 0.25;
		const maxY = this.groundY - 100;
		const y = Phaser.Math.Between(minY, maxY);

		const eid = createPlatformEntity(this.world, x, y, width, height);

		const sprite = this.add.rectangle(
			Position.x[eid],
			Position.y[eid],
			width,
			height,
			COLORS.platform,
		);
		sprite.setInteractive({ useHandCursor: true });
		this.platformSprites.set(eid, sprite);
	}

	private spawnEnemy() {
		if (this.isGameOver) return;

		const { Position } = getComponents(this.world);
		const playerX = this.playerKnight.x;

		const enemyType = Phaser.Math.Between(0, 2);
		let y: number;
		let color: number;
		const speed = GAME_CONFIG.platformSpeed + Phaser.Math.Between(20, 60);

		switch (enemyType) {
			case EnemyType.WALKER:
				y = this.groundY - 18;
				color = COLORS.enemyWalker;
				break;
			case EnemyType.FLYER:
				y = Phaser.Math.Between(this.height * 0.25, this.height * 0.5);
				color = COLORS.enemyFlyer;
				break;
			case EnemyType.SPIKER:
				y = this.groundY - 70;
				color = COLORS.enemySpiker;
				break;
			default:
				y = this.groundY - 18;
				color = COLORS.enemyWalker;
		}

		const spawnX = playerX + this.width + 100;
		const eid = createEnemyEntity(this.world, spawnX, y, enemyType, speed);

		const size = enemyType === EnemyType.FLYER ? 28 : 35;
		const sprite = this.add.rectangle(
			Position.x[eid],
			Position.y[eid],
			size,
			size,
		);
		sprite.setStrokeStyle(2, 0xff0000);
		sprite.setFillStyle(color, 0.5);
		sprite.setDepth(4);
		this.enemySprites.set(eid, sprite);
	}

	override update(time: number, delta: number) {
		if (this.isGameOver) {
			this.inputSystem.processGameOverInput();
			return;
		}

		const dt = delta / 1000;

		this.updateScore(delta);
		this.updateGround(dt);
		this.updatePlatforms(dt);
		this.updateEnemies(dt);
		this.updateGrappleAnchor();

		this.processPointerInput();

		this.updateKnightPhysics(dt);

		this.checkCollisions();

		this.processKnightCommands(time, dt);

		this.updateKnightAnimations();

		this.syncVisuals();

		this.drawDebugCollisions();

		this.parallax.update(this.cameras.main.scrollX);
	}

	private processPointerInput() {
		if (this.inputSystem.isPointerDown()) {
			const pos = this.inputSystem.getPointerPosition();

			const worldX = pos.x + this.cameras.main.scrollX;
			const worldY = pos.y + this.cameras.main.scrollY;

			this.tryGrapple(worldX, worldY);
		}
	}

	private updateKnightPhysics(dt: number) {
		if (this.playerKnight.grapple.active) {
			this.playerKnight.updateGrapplePhysics(dt, this.groundY);
			this.updateGrappleLine();
		} else if (this.rapierPhysics?.isInitialized()) {
		} else {
			this.playerKnight.updatePhysics(dt);
		}

		if (this.playerKnight.y > this.height + 100) {
			this.gameOver();
			return;
		}

		for (let i = this.allyKnights.length - 1; i >= 0; i--) {
			const ally = this.allyKnights[i];

			if (
				ally.y > this.height + 100 ||
				ally.x < this.groundBreakX - 100
			) {
				if (this.rapierPhysics?.isInitialized()) {
					this.rapierPhysics.removeCharacterBody(ally.eid);
				}
				this.aiSystem.unregisterKnight(ally);
				ally.destroy();
				this.allyKnights.splice(i, 1);
			}
		}
	}

	private processKnightCommands(time: number, dt: number) {
		this.aiSystem.updateGroundState(this.groundY, this.groundBreakX);

		const commands = this.inputSystem.getCommands();
		this.playerKnight.processCommands(commands, dt);

		for (const ally of this.allyKnights) {
			const aiCommands = this.aiSystem.getCommands(
				ally,
				this.playerKnight,
				time,
			);

			if (
				aiCommands.grapple &&
				aiCommands.grappleTarget &&
				!ally.grapple.active
			) {
				const target = aiCommands.grappleTarget;
				ally.startGrapple(target.x, target.y, target.platformEid);
			}

			ally.processCommands(aiCommands, dt);
		}
	}

	private updateKnightAnimations() {
		this.playerKnight.updateAnimation();

		for (const ally of this.allyKnights) {
			ally.updateAnimation();
		}
	}

	private updateGrappleLine() {
		if (this.playerKnight.grapple.active) {
			this.grappleLine.setTo(
				this.playerKnight.grapple.targetX,
				this.playerKnight.grapple.targetY,
				this.playerKnight.x,
				this.playerKnight.y,
			);
		}
	}

	private updateGrappleAnchor() {
		if (
			!this.playerKnight.grapple.active ||
			this.playerKnight.grapple.targetPlatformEid === null
		)
			return;

		const platforms = getPlatforms(this.world);
		if (!platforms.includes(this.playerKnight.grapple.targetPlatformEid)) {
			this.releaseGrapple();
		}
	}

	private updateScore(delta: number) {
		this.score += delta * 0.01;
		this.scoreText.setText(`Score: ${Math.floor(this.score)}`);
	}

	private updateGround(dt: number) {
		const breakSpeed = GAME_CONFIG.platformSpeed;
		this.groundBreakX += breakSpeed * dt;

		if (this.rapierPhysics?.isInitialized()) {
			this.rapierPhysics.updateGroundBreak(this.groundBreakX);
		}

		const { Position, Platform } = getComponents(this.world);
		const playerX = Position.x[this.playerKnight.eid];

		let rightmostX = this.groundBreakX;
		for (const [eid] of this.groundTileSprites) {
			const tileX = Position.x[eid];
			if (tileX > rightmostX) rightmostX = tileX;
		}

		const spawnAheadDistance = this.width + 400;
		while (rightmostX < playerX + spawnAheadDistance) {
			rightmostX += GROUND_TILE_WIDTH;
			this.spawnGroundTileAt(rightmostX);
		}

		const toRemove: number[] = [];
		for (const [eid, sprite] of this.groundTileSprites) {
			const tileX = Position.x[eid];
			const tileW = Platform.width[eid];

			if (tileX + tileW / 2 < this.groundBreakX) {
				const breakingTile = this.add.rectangle(
					sprite.x,
					sprite.y,
					GROUND_TILE_WIDTH - 2,
					GROUND_TILE_HEIGHT,
					COLORS.ground,
				);

				this.tweens.add({
					targets: breakingTile,
					y: breakingTile.y + 150,
					x: breakingTile.x - 30,
					angle: -45,
					alpha: 0,
					scaleX: 0.5,
					scaleY: 0.5,
					duration: 400,
					ease: 'Quad.easeIn',
					onComplete: () => breakingTile.destroy(),
				});

				sprite.destroy();
				toRemove.push(eid);
			}
		}

		for (const eid of toRemove) {
			this.groundTileSprites.delete(eid);
			destroyEntity(this.world, eid);
		}
	}

	private updatePlatforms(_dt: number) {
		const { Position, Platform } = getComponents(this.world);
		const platforms = getPlatforms(this.world);
		const playerX = this.playerKnight.x;

		const spawnAheadDistance = this.width + 300;
		while (this.worldExtentX < playerX + spawnAheadDistance) {
			this.worldExtentX += Phaser.Math.Between(150, 300);
			this.spawnPlatformAt(this.worldExtentX);
		}

		for (const eid of platforms) {
			const platX = Position.x[eid];
			const platWidth = Platform.width[eid];

			if (platX + platWidth / 2 < this.groundBreakX) {
				if (
					this.playerKnight.grapple.active &&
					this.playerKnight.grapple.targetPlatformEid === eid
				) {
					this.releaseGrapple();
				}

				const sprite = this.platformSprites.get(eid);
				if (sprite) {
					const breakingPlatform = this.add.rectangle(
						sprite.x,
						sprite.y,
						platWidth,
						24,
						COLORS.platform,
					);

					this.tweens.add({
						targets: breakingPlatform,
						y: breakingPlatform.y + 150,
						x: breakingPlatform.x - 30,
						angle: -30,
						alpha: 0,
						scaleX: 0.5,
						scaleY: 0.5,
						duration: 400,
						ease: 'Quad.easeIn',
						onComplete: () => breakingPlatform.destroy(),
					});

					sprite.destroy();
					this.platformSprites.delete(eid);
				}
				destroyEntity(this.world, eid);
			}
		}
	}

	private updateEnemies(dt: number) {
		const { Position, Velocity, Enemy, Platform } = getComponents(
			this.world,
		);
		const enemies = getEnemies(this.world);
		const platforms = getPlatforms(this.world);

		for (const eid of enemies) {
			Position.x[eid] += Velocity.x[eid] * dt;

			const enemyType = Enemy.type[eid];
			const enemySize = enemyType === EnemyType.FLYER ? 28 : 35;
			const halfSize = enemySize / 2;

			const enemyLeft = Position.x[eid] - halfSize;
			const enemyRight = Position.x[eid] + halfSize;
			const enemyTop = Position.y[eid] - halfSize;
			const enemyBottom = Position.y[eid] + halfSize;

			for (const platEid of platforms) {
				const isGround = Platform.isGround[platEid] === 1;
				if (isGround) continue;

				const platX = Position.x[platEid];
				const platY = Position.y[platEid];
				const platW = Platform.width[platEid];
				const platH = Platform.height[platEid];

				const surfaceLeft = platX - platW / 2;
				const surfaceRight = platX + platW / 2;
				const surfaceTop = platY - platH / 2;
				const surfaceBottom = platY + platH / 2;

				const horizontalOverlap =
					enemyRight > surfaceLeft && enemyLeft < surfaceRight;
				const verticalOverlap =
					enemyBottom > surfaceTop && enemyTop < surfaceBottom;

				if (horizontalOverlap && verticalOverlap) {
					const overlapLeft = enemyRight - surfaceLeft;
					const overlapRight = surfaceRight - enemyLeft;

					if (overlapLeft < overlapRight && Velocity.x[eid] < 0) {
						Position.x[eid] = surfaceRight + halfSize + 1;
					} else if (
						overlapRight < overlapLeft &&
						Velocity.x[eid] > 0
					) {
						Position.x[eid] = surfaceLeft - halfSize - 1;
					}
				}
			}

			if (Position.x[eid] < this.groundBreakX - 50) {
				const sprite = this.enemySprites.get(eid);
				if (sprite) {
					sprite.destroy();
					this.enemySprites.delete(eid);
				}
				destroyEntity(this.world, eid);
			}
		}
	}

	private syncVisuals() {
		this.playerKnight.syncVisuals();

		for (const ally of this.allyKnights) {
			ally.syncVisuals();
		}

		const { Position } = getComponents(this.world);
		const platforms = getPlatforms(this.world);
		for (const eid of platforms) {
			const sprite = this.platformSprites.get(eid);
			if (sprite) {
				sprite.setPosition(Position.x[eid], Position.y[eid]);
			}
		}

		const enemies = getEnemies(this.world);
		for (const eid of enemies) {
			const sprite = this.enemySprites.get(eid);
			if (sprite) {
				sprite.setPosition(Position.x[eid], Position.y[eid]);
			}
		}
	}

	private checkCollisions() {
		if (this.rapierPhysics?.isInitialized()) {
			this.rapierPhysics.syncPlatformsFromECS();

			this.updateKnightCollider(this.playerKnight);
			for (const ally of this.allyKnights) {
				this.updateKnightCollider(ally);
			}
		}

		if (!this.playerKnight.grapple.active) {
			this.checkKnightCollisionsRapier(this.playerKnight);
		}
		this.checkKnightEnemyCollisions(this.playerKnight);

		for (const ally of this.allyKnights) {
			this.checkKnightCollisionsRapier(ally);
			this.checkKnightEnemyCollisions(ally);
		}
	}

	private updateKnightCollider(knight: Knight): void {
		if (!this.rapierPhysics?.isInitialized()) return;

		const hitbox = knight.currentHitbox;
		const hitboxYOffset = knight.hitboxYOffset;

		if (!this.rapierPhysics.hasCharacterBody(knight.eid)) {
			this.rapierPhysics.createCharacterBody(
				knight.eid,
				knight.x,
				knight.y + hitboxYOffset,
				hitbox.width,
				hitbox.height,
			);
		} else {
			this.rapierPhysics.updateCharacterCollider(
				knight.eid,
				hitbox.width,
				hitbox.height,
			);
		}
	}

	private checkKnightCollisionsRapier(knight: Knight) {
		if (!this.rapierPhysics?.isInitialized()) {
			return;
		}

		const hitboxYOffset = knight.hitboxYOffset;

		if (knight.isWallHanging) {
			const ledgeY = knight.hangSurfaceY;
			const hitbox = knight.currentHitbox;
			const halfHeight = hitbox.height / 2;

			const handsOffset = 10;
			const hangY = ledgeY + halfHeight + handsOffset;

			this.rapierPhysics.freezeCharacter(knight.eid, knight.x, hangY);

			knight.y = ledgeY + halfHeight + handsOffset - hitboxYOffset;
			knight.vx = 0;
			knight.vy = 0;

			return;
		}

		const rapierVel = this.rapierPhysics.getCharacterVelocity(knight.eid);
		if (
			rapierVel &&
			Math.abs(rapierVel.x) < 1 &&
			Math.abs(rapierVel.y) < 1
		) {
			if (Math.abs(knight.vx) > 1 || Math.abs(knight.vy) > 1) {
				this.rapierPhysics.unfreezeCharacter(
					knight.eid,
					knight.vx,
					knight.vy,
				);
			}
		}

		const wantsToJump = knight.vy < -100;
		const jumpImpulse = wantsToJump
			? Math.abs(knight.vy)
			: GAME_CONFIG.jumpForce;

		const result = this.rapierPhysics.applyCharacterMovement(
			knight.eid,
			knight.vx,
			wantsToJump,
			jumpImpulse,
		);

		const collision = result.collision;

		const shouldStartHanging =
			!collision.isGrounded &&
			(collision.hitWallLeft || collision.hitWallRight) &&
			collision.canLedgeGrab &&
			!knight.isRecentlyClimbed() &&
			!knight.isRecentlyDropped();

		if (shouldStartHanging && collision.ledgeY !== null) {
			knight.hangSurfaceY = collision.ledgeY;
			const hitbox = knight.currentHitbox;
			const halfHeight = hitbox.height / 2;

			const handsOffset = 10;
			const snapY =
				collision.ledgeY + halfHeight + handsOffset - hitboxYOffset;

			knight.x = result.x;
			knight.y = snapY;
			knight.vx = 0;
			knight.vy = 0;

			this.rapierPhysics.freezeCharacter(
				knight.eid,
				knight.x,
				collision.ledgeY + halfHeight + handsOffset,
			);
		} else {
			knight.x = result.x;
			knight.y = result.y - hitboxYOffset;

			const vel = this.rapierPhysics.getCharacterVelocity(knight.eid);
			if (vel) {
				knight.vx = vel.x;
				knight.vy = vel.y;
			}
		}

		if (collision.isGrounded) {
			knight.setState(KnightState.GROUNDED);
			knight.clearState(KnightState.WALL_SLIDING);
			knight.clearState(KnightState.WALL_HANGING);
			knight.clearState(KnightState.WALL_LEFT);

			if (Math.abs(knight.vx) < 10) {
				knight.vx = 0;
			}
		} else {
			knight.clearState(KnightState.GROUNDED);
		}

		if (collision.hitWallLeft || collision.hitWallRight) {
			if (collision.hitWallLeft) {
				knight.setState(KnightState.WALL_LEFT);
				if (knight.vx < 0) knight.vx = 0;
			} else {
				knight.clearState(KnightState.WALL_LEFT);
				if (knight.vx > 0) knight.vx = 0;
			}

			if (!collision.isGrounded) {
				if (shouldStartHanging) {
					knight.setState(KnightState.WALL_HANGING);
					knight.clearState(KnightState.WALL_SLIDING);
				} else if (!collision.canLedgeGrab) {
					knight.setState(KnightState.WALL_SLIDING);
					knight.clearState(KnightState.WALL_HANGING);

					if (this.rapierPhysics?.isInitialized()) {
						this.rapierPhysics.unfreezeCharacter(knight.eid);
					}
				}
			} else {
				if (this.rapierPhysics?.isInitialized()) {
					this.rapierPhysics.unfreezeCharacter(knight.eid);
				}
			}
		} else {
			const wasHanging = knight.isWallHanging;
			knight.clearState(KnightState.WALL_SLIDING);
			knight.clearState(KnightState.WALL_HANGING);
			knight.clearState(KnightState.WALL_LEFT);

			if (wasHanging && this.rapierPhysics?.isInitialized()) {
				this.rapierPhysics.unfreezeCharacter(knight.eid);
			}
		}

		if (collision.hitCeiling) {
		}
	}

	private drawDebugCollisions() {
		if (!this.debugEnabled) return;

		this.debugGraphics.clear();

		const knight = this.playerKnight;
		const hitbox = knight.currentHitbox;
		const hitboxYOffset = knight.hitboxYOffset;
		const collisionY = knight.y + hitboxYOffset;
		const knightFeet = collisionY + hitbox.height / 2;

		this.debugGraphics.lineStyle(2, 0x00ff00, 1);
		this.debugGraphics.strokeRect(
			knight.x - hitbox.width / 2,
			collisionY - hitbox.height / 2,
			hitbox.width,
			hitbox.height,
		);

		this.debugGraphics.lineStyle(2, 0xffff00, 1);
		this.debugGraphics.lineBetween(
			knight.x - 30,
			knightFeet,
			knight.x + 30,
			knightFeet,
		);

		if (Math.abs(knight.vy) > 1) {
			this.debugGraphics.lineStyle(2, 0xffffff, 1);
			const arrowLength = Math.min(Math.abs(knight.vy) * 0.3, 80);
			const arrowY = knight.vy > 0 ? arrowLength : -arrowLength;
			this.debugGraphics.lineBetween(
				knight.x,
				knight.y,
				knight.x,
				knight.y + arrowY,
			);
		}
		if (Math.abs(knight.vx) > 1) {
			this.debugGraphics.lineStyle(2, 0x0088ff, 1);
			const arrowLength = Math.min(Math.abs(knight.vx) * 0.3, 80);
			const arrowX = knight.vx > 0 ? arrowLength : -arrowLength;
			this.debugGraphics.lineBetween(
				knight.x,
				knight.y,
				knight.x + arrowX,
				knight.y,
			);
		}

		if (knight.isGrounded) {
			this.debugGraphics.lineStyle(3, 0x00ff00, 1);
			this.debugGraphics.strokeCircle(
				knight.x,
				knight.y - hitbox.height / 2 - 10,
				5,
			);
		}
	}

	private checkKnightEnemyCollisions(knight: Knight) {
		const { Position } = getComponents(this.world);
		const enemies = getEnemies(this.world);
		const hitbox = knight.currentHitbox;
		const hitboxYOffset = knight.hitboxYOffset;
		const collisionY = knight.y + hitboxYOffset;

		for (const enemyEid of enemies) {
			const ex = Position.x[enemyEid];
			const ey = Position.y[enemyEid];
			const enemySize = 35;

			if (knight.isAttacking) {
				const swordHit = this.checkSwordHit(knight, ex, ey, enemySize);
				if (swordHit) {
					const sprite = this.enemySprites.get(enemyEid);
					if (sprite) {
						sprite.destroy();
						this.enemySprites.delete(enemyEid);
					}
					destroyEntity(this.world, enemyEid);
					this.score += 50;
					continue;
				}
			}

			const bodyCollides =
				knight.x + hitbox.width / 2 > ex - enemySize / 2 &&
				knight.x - hitbox.width / 2 < ex + enemySize / 2 &&
				collisionY + hitbox.height / 2 > ey - enemySize / 2 &&
				collisionY - hitbox.height / 2 < ey + enemySize / 2;

			if (bodyCollides) {
				if (knight.isPlayer) {
					this.gameOver();
					return;
				} else {
					knight.die();
				}
			}
		}
	}

	private checkSwordHit(
		knight: Knight,
		enemyX: number,
		enemyY: number,
		enemySize: number,
	): boolean {
		const direction = knight.facingRight ? 1 : -1;
		const swordCenterX =
			knight.x +
			(KNIGHT_SWORD_HITBOX.offsetX + KNIGHT_SWORD_HITBOX.width / 2) *
				direction;
		const swordCenterY = knight.y + KNIGHT_SWORD_HITBOX.offsetY;

		const swordLeft = swordCenterX - KNIGHT_SWORD_HITBOX.width / 2;
		const swordRight = swordCenterX + KNIGHT_SWORD_HITBOX.width / 2;
		const swordTop = swordCenterY - KNIGHT_SWORD_HITBOX.height / 2;
		const swordBottom = swordCenterY + KNIGHT_SWORD_HITBOX.height / 2;

		const enemyLeft = enemyX - enemySize / 2;
		const enemyRight = enemyX + enemySize / 2;
		const enemyTop = enemyY - enemySize / 2;
		const enemyBottom = enemyY + enemySize / 2;

		return (
			swordRight > enemyLeft &&
			swordLeft < enemyRight &&
			swordBottom > enemyTop &&
			swordTop < enemyBottom
		);
	}

	private gameOver() {
		this.isGameOver = true;
		if (this.enemySpawnTimer) this.enemySpawnTimer.destroy();
		if (this.allySpawnTimer) this.allySpawnTimer.destroy();
		this.releaseGrapple();
		this.playerKnight.die();

		const centerX = this.width / 2;
		const centerY = this.height / 2;

		this.time.delayedCall(500, () => {
			this.add
				.text(centerX, centerY, 'GAME OVER', {
					fontSize: '56px',
					color: COLORS.gameOverText,
					fontStyle: 'bold',
				})
				.setOrigin(0.5)
				.setScrollFactor(0)
				.setDepth(100);

			this.add
				.text(
					centerX,
					centerY + 60,
					`Final Score: ${Math.floor(this.score)}`,
					{
						fontSize: '28px',
						color: COLORS.scoreText,
					},
				)
				.setOrigin(0.5)
				.setScrollFactor(0)
				.setDepth(100);

			this.add
				.text(centerX, centerY + 110, 'Tap or Press SPACE to Restart', {
					fontSize: '20px',
					color: COLORS.scoreText,
				})
				.setOrigin(0.5)
				.setScrollFactor(0)
				.setDepth(100);
		});
	}

	private restartGame() {
		this.inputSystem.destroy();
		this.aiSystem.destroy();

		if (this.rapierPhysics) {
			this.rapierPhysics.destroy();
		}

		for (const ally of this.allyKnights) {
			ally.destroy();
		}

		this.score = 0;
		this.isGameOver = false;
		this.groundBreakX = 0;
		this.worldExtentX = 0;

		this.scene.restart();
	}
}
