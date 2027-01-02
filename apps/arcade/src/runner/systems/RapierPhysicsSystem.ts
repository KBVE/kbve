import Phaser from 'phaser';
import { RAPIER, createRapierPhysics } from '@kbve/laser/phaser';

(globalThis as { Phaser?: typeof Phaser }).Phaser ??= Phaser;
import { getComponents, getPlatforms, type GameWorld } from '../ecs';

export interface CollisionResult {
	isGrounded: boolean;
	hitWallLeft: boolean;
	hitWallRight: boolean;
	hitCeiling: boolean;
	wallNormal: { x: number; y: number } | null;
	groundNormal: { x: number; y: number } | null;
	groundY: number | null;
	canLedgeGrab: boolean;
	ledgeY: number | null;
}

type RapierPhysicsConnector = ReturnType<typeof createRapierPhysics>;

interface PlatformBody {
	eid: number;
	rigidBody: RAPIER.RigidBody;
	collider: RAPIER.Collider;
}

interface CharacterBody {
	rigidBody: RAPIER.RigidBody;
	collider: RAPIER.Collider;
	width: number;
	height: number;
}

const GRAVITY = 980;
const MAX_FALL_SPEED = 600;

const COLLISION_GROUP_CHARACTER = 0x0001;
const COLLISION_GROUP_PLATFORM = 0x0002;

const CHARACTER_COLLISION_GROUPS =
	(COLLISION_GROUP_CHARACTER << 16) | COLLISION_GROUP_PLATFORM;

const PLATFORM_COLLISION_GROUPS =
	(COLLISION_GROUP_PLATFORM << 16) | COLLISION_GROUP_CHARACTER;

export class RapierPhysicsSystem {
	private scene: Phaser.Scene;
	private gameWorld: GameWorld;
	private rapierPhysics: RapierPhysicsConnector | null = null;
	private world: RAPIER.World | null = null;

	private characterBodies: Map<number, CharacterBody> = new Map();

	private platformBodies: Map<number, PlatformBody> = new Map();

	private initialized: boolean = false;

	constructor(scene: Phaser.Scene, world: GameWorld) {
		this.scene = scene;
		this.gameWorld = world;
	}

	async initialize(): Promise<void> {
		if (this.initialized) return;

		try {
			await RAPIER.init();
			console.log('[RapierPhysicsSystem] RAPIER WASM initialized');

			this.rapierPhysics = createRapierPhysics(
				{ x: 0, y: GRAVITY },
				this.scene,
			);

			this.world = this.rapierPhysics.getWorld();
			console.log(
				'[RapierPhysicsSystem] World created with gravity:',
				GRAVITY,
			);

			this.rapierPhysics.debugger(false);

			this.initialized = true;
			console.log('[RapierPhysicsSystem] Initialized successfully');
		} catch (error) {
			console.error('[RapierPhysicsSystem] Failed to initialize:', error);
			throw error;
		}
	}

	createCharacterBody(
		eid: number,
		x: number,
		y: number,
		hitboxWidth: number,
		hitboxHeight: number,
	): void {
		if (!this.world) {
			console.warn(
				'[RapierPhysicsSystem] Cannot create character body - not initialized',
			);
			return;
		}

		if (this.characterBodies.has(eid)) {
			this.removeCharacterBody(eid);
		}

		const bodyDesc = RAPIER.RigidBodyDesc.dynamic()
			.setTranslation(x, y)
			.setLinearDamping(0)
			.setAngularDamping(1000)
			.lockRotations();

		const rigidBody = this.world.createRigidBody(bodyDesc);

		const colliderDesc = RAPIER.ColliderDesc.cuboid(
			hitboxWidth / 2,
			hitboxHeight / 2,
		)
			.setFriction(0.0)
			.setRestitution(0.0)
			.setCollisionGroups(CHARACTER_COLLISION_GROUPS);

		const collider = this.world.createCollider(colliderDesc, rigidBody);

		this.characterBodies.set(eid, {
			rigidBody,
			collider,
			width: hitboxWidth,
			height: hitboxHeight,
		});

		console.log(
			'[RapierPhysicsSystem] Dynamic character body created for eid:',
			eid,
			'at',
			x,
			y,
			'with ghosting enabled',
		);
	}

	removeCharacterBody(eid: number): void {
		const body = this.characterBodies.get(eid);
		if (body && this.world) {
			this.world.removeRigidBody(body.rigidBody);
			this.characterBodies.delete(eid);
		}
	}

	hasCharacterBody(eid: number): boolean {
		return this.characterBodies.has(eid);
	}

	updateCharacterCollider(
		eid: number,
		hitboxWidth: number,
		hitboxHeight: number,
	): void {
		if (!this.world) return;

		const body = this.characterBodies.get(eid);
		if (!body) return;

		if (body.width === hitboxWidth && body.height === hitboxHeight) {
			return;
		}

		const heightDiff = body.height - hitboxHeight;
		const pos = body.rigidBody.translation();

		this.world.removeCollider(body.collider, false);

		const colliderDesc = RAPIER.ColliderDesc.cuboid(
			hitboxWidth / 2,
			hitboxHeight / 2,
		)
			.setFriction(0.0)
			.setRestitution(0.0)
			.setCollisionGroups(CHARACTER_COLLISION_GROUPS);
		body.collider = this.world.createCollider(colliderDesc, body.rigidBody);

		if (Math.abs(heightDiff) > 1) {
			body.rigidBody.setTranslation(
				{ x: pos.x, y: pos.y + heightDiff / 2 },
				true,
			);
		}

		body.width = hitboxWidth;
		body.height = hitboxHeight;
	}

	createGround(_groundY: number, _groundBreakX: number): void {
	}

	updateGroundBreak(_groundBreakX: number): void {
	}

	syncPlatformsFromECS(): void {
		if (!this.world) return;

		const { Position, Platform } = getComponents(this.gameWorld);
		const platforms = getPlatforms(this.gameWorld);

		const seenPlatforms = new Set<number>();

		for (const eid of platforms) {
			seenPlatforms.add(eid);

			const x = Position.x[eid];
			const y = Position.y[eid];
			const width = Platform.width[eid];
			const height = Platform.height[eid];

			const existing = this.platformBodies.get(eid);

			if (existing) {
				const translation = existing.rigidBody.translation();
				if (
					Math.abs(translation.x - x) > 0.1 ||
					Math.abs(translation.y - y) > 0.1
				) {
					existing.rigidBody.setTranslation({ x, y }, true);
				}
			} else {
				const bodyDesc = RAPIER.RigidBodyDesc.fixed().setTranslation(
					x,
					y,
				);

				const rigidBody = this.world.createRigidBody(bodyDesc);
				const colliderDesc = RAPIER.ColliderDesc.cuboid(
					width / 2,
					height / 2,
				)
					.setFriction(0.5)
					.setCollisionGroups(PLATFORM_COLLISION_GROUPS);

				const collider = this.world.createCollider(
					colliderDesc,
					rigidBody,
				);

				this.platformBodies.set(eid, { eid, rigidBody, collider });
			}
		}

		for (const [eid, platformBody] of this.platformBodies) {
			if (!seenPlatforms.has(eid)) {
				this.world.removeRigidBody(platformBody.rigidBody);
				this.platformBodies.delete(eid);
			}
		}
	}

	applyCharacterMovement(
		eid: number,
		inputVelocityX: number,
		wantsToJump: boolean,
		jumpImpulse: number,
	): { x: number; y: number; collision: CollisionResult } {
		const body = this.characterBodies.get(eid);

		const defaultCollision: CollisionResult = {
			isGrounded: false,
			hitWallLeft: false,
			hitWallRight: false,
			hitCeiling: false,
			wallNormal: null,
			groundNormal: null,
			groundY: null,
			canLedgeGrab: false,
			ledgeY: null,
		};

		if (!this.world || !body) {
			return { x: 0, y: 0, collision: defaultCollision };
		}

		const rigidBody = body.rigidBody;
		const currentVel = rigidBody.linvel();
		const pos = rigidBody.translation();

		const collision = this.checkCollisions(eid);

		let newVelY = currentVel.y;
		let newVelX = inputVelocityX;

		if (newVelY > MAX_FALL_SPEED) {
			newVelY = MAX_FALL_SPEED;
		}

		if (wantsToJump && collision.isGrounded) {
			newVelY = -jumpImpulse;
		}

		if (collision.canLedgeGrab && !collision.isGrounded) {
			newVelY = 0;
			newVelX = 0;
			rigidBody.setGravityScale(0, true);
		} else {
			rigidBody.setGravityScale(1, true);
		}

		rigidBody.setLinvel({ x: newVelX, y: newVelY }, true);

		return {
			x: pos.x,
			y: pos.y,
			collision,
		};
	}

	private checkCollisions(eid: number): CollisionResult {
		const body = this.characterBodies.get(eid);
		const result: CollisionResult = {
			isGrounded: false,
			hitWallLeft: false,
			hitWallRight: false,
			hitCeiling: false,
			wallNormal: null,
			groundNormal: null,
			groundY: null,
			canLedgeGrab: false,
			ledgeY: null,
		};

		if (!this.world || !body) return result;

		const pos = body.rigidBody.translation();
		const halfWidth = body.width / 2;
		const halfHeight = body.height / 2;

		const groundRay = new RAPIER.Ray(
			{ x: pos.x, y: pos.y + halfHeight },
			{ x: 0, y: 1 },
		);

		const groundHit = this.world.castRay(
			groundRay,
			4,
			true,
			undefined,
			undefined,
			body.collider,
		);

		if (groundHit) {
			result.isGrounded = true;
			result.groundNormal = { x: 0, y: -1 };
			result.groundY = pos.y + halfHeight + groundHit.timeOfImpact;
		}

		const ceilingRay = new RAPIER.Ray(
			{ x: pos.x, y: pos.y - halfHeight },
			{ x: 0, y: -1 },
		);
		const ceilingHit = this.world.castRay(
			ceilingRay,
			2,
			true,
			undefined,
			undefined,
			body.collider,
		);
		if (ceilingHit) {
			result.hitCeiling = true;
		}

		if (result.isGrounded) {
			return result;
		}

		const SQRT2_INV = 0.7071067811865476;
		const rayDistance = 12;

		const directions = [
			{ x: 1, y: 0 },
			{ x: SQRT2_INV, y: SQRT2_INV },
			{ x: 0, y: 1 },
			{ x: -SQRT2_INV, y: SQRT2_INV },
			{ x: -1, y: 0 },
			{ x: -SQRT2_INV, y: -SQRT2_INV },
			{ x: 0, y: -1 },
			{ x: SQRT2_INV, y: -SQRT2_INV },
		];

		const origins = {
			topCenter: { x: pos.x, y: pos.y - halfHeight },
			topLeft: { x: pos.x - halfWidth, y: pos.y - halfHeight },
			topRight: { x: pos.x + halfWidth, y: pos.y - halfHeight },
			middleLeft: { x: pos.x - halfWidth, y: pos.y },
			middleRight: { x: pos.x + halfWidth, y: pos.y },
			bottomCenter: { x: pos.x, y: pos.y + halfHeight },
			bottomLeft: { x: pos.x - halfWidth, y: pos.y + halfHeight },
			bottomRight: { x: pos.x + halfWidth, y: pos.y + halfHeight },
			upperLeft: { x: pos.x - halfWidth, y: pos.y - halfHeight * 0.5 },
			upperRight: { x: pos.x + halfWidth, y: pos.y - halfHeight * 0.5 },
			lowerLeft: { x: pos.x - halfWidth, y: pos.y + halfHeight * 0.5 },
			lowerRight: { x: pos.x + halfWidth, y: pos.y + halfHeight * 0.5 },
		};

		const castRay = (
			origin: { x: number; y: number },
			dir: { x: number; y: number },
		): number | null => {
			const ray = new RAPIER.Ray(origin, dir);
			const hit = this.world!.castRay(
				ray,
				rayDistance,
				true,
				undefined,
				undefined,
				body.collider,
			);
			return hit !== null ? hit.timeOfImpact : null;
		};

		const hitsWithin = (
			origin: { x: number; y: number },
			dir: { x: number; y: number },
			maxDist: number = rayDistance,
		): boolean => {
			const dist = castRay(origin, dir);
			return dist !== null && dist < maxDist;
		};

		const wallDetectDist = 8;

		const leftWallHits = {
			top: hitsWithin(origins.topLeft, directions[4], wallDetectDist),
			upper: hitsWithin(origins.upperLeft, directions[4], wallDetectDist),
			middle: hitsWithin(
				origins.middleLeft,
				directions[4],
				wallDetectDist,
			),
			lower: hitsWithin(origins.lowerLeft, directions[4], wallDetectDist),
			bottom: hitsWithin(
				origins.bottomLeft,
				directions[4],
				wallDetectDist,
			),
		};

		const rightWallHits = {
			top: hitsWithin(origins.topRight, directions[0], wallDetectDist),
			upper: hitsWithin(
				origins.upperRight,
				directions[0],
				wallDetectDist,
			),
			middle: hitsWithin(
				origins.middleRight,
				directions[0],
				wallDetectDist,
			),
			lower: hitsWithin(
				origins.lowerRight,
				directions[0],
				wallDetectDist,
			),
			bottom: hitsWithin(
				origins.bottomRight,
				directions[0],
				wallDetectDist,
			),
		};

		const diagonalHits = {
			topLeftUp: hitsWithin(origins.topLeft, directions[6], rayDistance),
			topLeftUpOut: hitsWithin(
				origins.topLeft,
				directions[5],
				rayDistance,
			),
			topLeftOut: hitsWithin(
				origins.topLeft,
				directions[4],
				wallDetectDist,
			),
			topLeftDown: hitsWithin(
				origins.topLeft,
				directions[3],
				rayDistance,
			),

			topRightUp: hitsWithin(
				origins.topRight,
				directions[6],
				rayDistance,
			),
			topRightUpOut: hitsWithin(
				origins.topRight,
				directions[7],
				rayDistance,
			),
			topRightOut: hitsWithin(
				origins.topRight,
				directions[0],
				wallDetectDist,
			),
			topRightDown: hitsWithin(
				origins.topRight,
				directions[1],
				rayDistance,
			),

			upperLeftUpOut: hitsWithin(
				origins.upperLeft,
				directions[5],
				rayDistance,
			),
			upperRightUpOut: hitsWithin(
				origins.upperRight,
				directions[7],
				rayDistance,
			),

			bottomLeftDown: hitsWithin(origins.bottomLeft, directions[2], 6),
			bottomRightDown: hitsWithin(origins.bottomRight, directions[2], 6),
			bottomLeftOut: hitsWithin(
				origins.bottomLeft,
				directions[3],
				rayDistance,
			),
			bottomRightOut: hitsWithin(
				origins.bottomRight,
				directions[1],
				rayDistance,
			),
		};

		const leftWallContactCount = [
			leftWallHits.upper,
			leftWallHits.middle,
			leftWallHits.lower,
		].filter((h) => h).length;
		const leftHasBodyContact = leftWallContactCount >= 1;
		const leftHasTopSpace =
			!leftWallHits.top &&
			!diagonalHits.topLeftUp &&
			!diagonalHits.topLeftUpOut;
		const leftHasGroundBelow =
			leftWallHits.bottom ||
			diagonalHits.bottomLeftDown ||
			diagonalHits.bottomLeftOut;

		const rightWallContactCount = [
			rightWallHits.upper,
			rightWallHits.middle,
			rightWallHits.lower,
		].filter((h) => h).length;
		const rightHasBodyContact = rightWallContactCount >= 1;
		const rightHasTopSpace =
			!rightWallHits.top &&
			!diagonalHits.topRightUp &&
			!diagonalHits.topRightUpOut;
		const rightHasGroundBelow =
			rightWallHits.bottom ||
			diagonalHits.bottomRightDown ||
			diagonalHits.bottomRightOut;

		const findLedgeSurfaceY = (
			wallSide: 'left' | 'right',
			wallHits: typeof leftWallHits,
		): number => {
			const dirX = wallSide === 'left' ? -1 : 1;
			const startX =
				wallSide === 'left' ? pos.x - halfWidth : pos.x + halfWidth;

			let highY = pos.y - halfHeight;
			let lowY = pos.y - halfHeight * 0.5;

			if (!wallHits.upper && wallHits.middle) {
				highY = pos.y - halfHeight * 0.5;
				lowY = pos.y;
			}

			for (let i = 0; i < 5; i++) {
				const midY = (highY + lowY) / 2;
				const ray = new RAPIER.Ray(
					{ x: startX, y: midY },
					{ x: dirX, y: 0 },
				);
				const hit = this.world!.castRay(
					ray,
					wallDetectDist,
					true,
					undefined,
					undefined,
					body.collider,
				);

				if (hit) {
					lowY = midY;
				} else {
					highY = midY;
				}
			}

			return highY;
		};

		if (leftHasBodyContact) {
			result.hitWallLeft = true;
			result.wallNormal = { x: 1, y: 0 };

			const isLedgeGrab =
				leftHasTopSpace &&
				!leftHasGroundBelow &&
				(leftWallHits.middle || leftWallHits.upper);

			if (isLedgeGrab) {
				result.canLedgeGrab = true;
				const surfaceY = findLedgeSurfaceY('left', leftWallHits);
				result.ledgeY = surfaceY;
			}
		}

		if (rightHasBodyContact) {
			result.hitWallRight = true;
			if (!result.canLedgeGrab) {
				result.wallNormal = { x: -1, y: 0 };
			}

			const isLedgeGrab =
				rightHasTopSpace &&
				!rightHasGroundBelow &&
				(rightWallHits.middle || rightWallHits.upper);

			if (isLedgeGrab && !result.canLedgeGrab) {
				result.canLedgeGrab = true;
				const surfaceY = findLedgeSurfaceY('right', rightWallHits);
				result.ledgeY = surfaceY;
			}
		}

		return result;
	}

	getCharacterPosition(eid: number): { x: number; y: number } | null {
		const body = this.characterBodies.get(eid);
		if (!body) return null;

		const pos = body.rigidBody.translation();
		return { x: pos.x, y: pos.y };
	}

	getCharacterVelocity(eid: number): { x: number; y: number } | null {
		const body = this.characterBodies.get(eid);
		if (!body) return null;

		const vel = body.rigidBody.linvel();
		return { x: vel.x, y: vel.y };
	}

	setCharacterPosition(eid: number, x: number, y: number): void {
		const body = this.characterBodies.get(eid);
		if (!body) return;

		body.rigidBody.setTranslation({ x, y }, true);
		body.rigidBody.setLinvel({ x: 0, y: 0 }, true);
	}

	snapCharacterPosition(eid: number, x: number, y: number): void {
		const body = this.characterBodies.get(eid);
		if (!body) return;

		body.rigidBody.setTranslation({ x, y }, true);
	}

	setCharacterGravityEnabled(eid: number, enabled: boolean): void {
		const body = this.characterBodies.get(eid);
		if (!body) return;

		body.rigidBody.setGravityScale(enabled ? 1 : 0, true);
	}

	freezeCharacter(eid: number, x: number, y: number): void {
		const body = this.characterBodies.get(eid);
		if (!body) return;

		body.rigidBody.setTranslation({ x, y }, true);
		body.rigidBody.setLinvel({ x: 0, y: 0 }, true);
		body.rigidBody.setGravityScale(0, true);
	}

	unfreezeCharacter(
		eid: number,
		velocityX?: number,
		velocityY?: number,
	): void {
		const body = this.characterBodies.get(eid);
		if (!body) return;

		body.rigidBody.setGravityScale(1, true);

		if (velocityX !== undefined || velocityY !== undefined) {
			const currentVel = body.rigidBody.linvel();
			body.rigidBody.setLinvel(
				{
					x: velocityX ?? currentVel.x,
					y: velocityY ?? currentVel.y,
				},
				true,
			);
		}
	}

	moveCharacter(
		eid: number,
		_currentX: number,
		_currentY: number,
		desiredVelocityX: number,
		desiredVelocityY: number,
		_deltaTime: number,
	): { newX: number; newY: number; collision: CollisionResult } {
		const wantsToJump = desiredVelocityY < -100;
		const jumpImpulse = wantsToJump ? Math.abs(desiredVelocityY) : 0;

		const result = this.applyCharacterMovement(
			eid,
			desiredVelocityX,
			wantsToJump,
			jumpImpulse,
		);

		return {
			newX: result.x,
			newY: result.y,
			collision: result.collision,
		};
	}

	isInitialized(): boolean {
		return this.initialized;
	}

	enableDebug(enabled: boolean): void {
		if (this.rapierPhysics) {
			this.rapierPhysics.debugger(enabled);
		}
	}

	destroy(): void {
		if (this.world) {
			for (const [, platformBody] of this.platformBodies) {
				this.world.removeRigidBody(platformBody.rigidBody);
			}
			this.platformBodies.clear();

			for (const [, body] of this.characterBodies) {
				this.world.removeRigidBody(body.rigidBody);
			}
			this.characterBodies.clear();
		}

		if (this.rapierPhysics) {
			this.rapierPhysics.free();
			this.rapierPhysics = null;
		}

		this.world = null;
		this.initialized = false;
		console.log('[RapierPhysicsSystem] Destroyed');
	}
}
