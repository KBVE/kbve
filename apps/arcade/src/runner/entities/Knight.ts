import Phaser from 'phaser';
import {
	KNIGHT_HITBOX,
	KNIGHT_CROUCH_HITBOX,
	KNIGHT_HANG_HITBOX,
	KNIGHT_FEET_OFFSET,
	KNIGHT_ANIMATIONS,
} from '../sprites';
import { GAME_CONFIG } from '../config';
import { getComponents, type GameWorld } from '../ecs';

export const KnightState = {
	NONE: 0,
	GROUNDED: 1 << 0,
	CROUCHING: 1 << 1,
	ATTACKING: 1 << 2,
	TURNING: 1 << 3,
	SWINGING: 1 << 4,
	DEAD: 1 << 5,
	INVULNERABLE: 1 << 6,
	FACING_RIGHT: 1 << 7,
	ROLLING: 1 << 12,
	WALL_SLIDING: 1 << 13,
	WALL_LEFT: 1 << 14,
	WALL_HANGING: 1 << 15,
} as const;

export const KnightAnim = {
	IDLE: 0 << 8,
	RUN: 1 << 8,
	JUMP: 2 << 8,
	JUMP_FALL_TRANSITION: 3 << 8,
	FALL: 4 << 8,
	SWING: 5 << 8,
	CROUCH: 6 << 8,
	CROUCH_WALK: 7 << 8,
	ATTACK: 8 << 8,
	TURN: 9 << 8,
	ROLL: 10 << 8,
	DEATH: 11 << 8,
	WALL_SLIDE: 12 << 8,
	WALL_CLIMB: 13 << 8,
	WALL_HANG: 14 << 8,
	MASK: 0xf << 8,
} as const;

export type KnightStateFlags = number;

export interface KnightCommands {
	moveLeft: boolean;
	moveRight: boolean;
	jump: boolean;
	holdingUp: boolean;
	crouch: boolean;
	attack: boolean;
	roll: boolean;
	grapple: boolean;
	grappleTarget: { x: number; y: number; platformEid: number } | null;
}

export const emptyCommands: KnightCommands = {
	moveLeft: false,
	moveRight: false,
	jump: false,
	holdingUp: false,
	crouch: false,
	attack: false,
	roll: false,
	grapple: false,
	grappleTarget: null,
};

export interface GrappleState {
	active: boolean;
	targetX: number;
	targetY: number;
	targetPlatformEid: number | null;
	ropeLength: number;
	angle: number;
	angularVelocity: number;
}

const createGrappleState = (): GrappleState => ({
	active: false,
	targetX: 0,
	targetY: 0,
	targetPlatformEid: null,
	ropeLength: 0,
	angle: 0,
	angularVelocity: 0,
});

export class Knight {
	public eid: number;

	private _state: KnightStateFlags = KnightState.FACING_RIGHT;

	public sprite: Phaser.GameObjects.Sprite | null = null;
	public hitboxDebug: Phaser.GameObjects.Rectangle | null = null;

	public grapple: GrappleState = createGrappleState();

	public visualX: number = 0;
	public visualY: number = 0;

	private attackStartTime: number = 0;
	private static readonly ATTACK_DURATIONS = [400, 580, 800];
	private static readonly COMBO_WINDOW = 350;
	private comboStage: number = 0;
	private lastAttackEndTime: number = 0;

	private rollStartTime: number = 0;
	private static readonly ROLL_DURATION = 700;
	private static readonly ROLL_SPEED = 500;

	private climbStartTime: number = 0;
	private dropStartTime: number = 0;

	public hangSurfaceY: number = 0;

	public lastGapPlatformEid: number = -1;
	public lastGapSelectionTime: number = 0;

	private world: GameWorld;

	public isPlayer: boolean;

	constructor(world: GameWorld, eid: number, isPlayer: boolean = false) {
		this.world = world;
		this.eid = eid;
		this.isPlayer = isPlayer;

		const { Position } = getComponents(world);
		this.visualX = Position.x[eid];
		this.visualY = Position.y[eid];
	}

	hasState(flag: number): boolean {
		return (this._state & flag) !== 0;
	}

	setState(flag: number): void {
		this._state |= flag;
	}

	clearState(flag: number): void {
		this._state &= ~flag;
	}

	toggleState(flag: number): void {
		this._state ^= flag;
	}

	get state(): KnightStateFlags {
		return this._state;
	}

	get isGrounded(): boolean {
		return this.hasState(KnightState.GROUNDED);
	}

	get isCrouching(): boolean {
		return this.hasState(KnightState.CROUCHING);
	}

	get isAttacking(): boolean {
		return this.hasState(KnightState.ATTACKING);
	}

	get isTurning(): boolean {
		return this.hasState(KnightState.TURNING);
	}

	get isSwinging(): boolean {
		return this.hasState(KnightState.SWINGING);
	}

	get isDead(): boolean {
		return this.hasState(KnightState.DEAD);
	}

	get isRolling(): boolean {
		return this.hasState(KnightState.ROLLING);
	}

	get isWallSliding(): boolean {
		return this.hasState(KnightState.WALL_SLIDING);
	}

	get isWallHanging(): boolean {
		return this.hasState(KnightState.WALL_HANGING);
	}

	get wallOnLeft(): boolean {
		return this.hasState(KnightState.WALL_LEFT);
	}

	get facingRight(): boolean {
		return this.hasState(KnightState.FACING_RIGHT);
	}

	get currentAnim(): number {
		return this._state & KnightAnim.MASK;
	}

	setAnim(anim: number): boolean {
		const current = this._state & KnightAnim.MASK;
		if (current === anim) return false;
		this._state = (this._state & ~KnightAnim.MASK) | anim;
		return true;
	}

	get currentHitbox() {
		if (this.isWallHanging) return KNIGHT_HANG_HITBOX;
		if (this.isCrouching) return KNIGHT_CROUCH_HITBOX;
		return KNIGHT_HITBOX;
	}

	get hitboxYOffset(): number {
		return (KNIGHT_HITBOX.height - this.currentHitbox.height) / 2;
	}

	get x(): number {
		const { Position } = getComponents(this.world);
		return Position.x[this.eid];
	}

	set x(value: number) {
		const { Position } = getComponents(this.world);
		Position.x[this.eid] = value;
	}

	get y(): number {
		const { Position } = getComponents(this.world);
		return Position.y[this.eid];
	}

	set y(value: number) {
		const { Position } = getComponents(this.world);
		Position.y[this.eid] = value;
	}

	get vx(): number {
		const { Velocity } = getComponents(this.world);
		return Velocity.x[this.eid];
	}

	set vx(value: number) {
		const { Velocity } = getComponents(this.world);
		Velocity.x[this.eid] = value;
	}

	get vy(): number {
		const { Velocity } = getComponents(this.world);
		return Velocity.y[this.eid];
	}

	set vy(value: number) {
		const { Velocity } = getComponents(this.world);
		Velocity.y[this.eid] = value;
	}

	processCommands(commands: KnightCommands, dt: number): void {
		if (this.isDead) return;
		if (this.grapple.active) return;

		if (this.isRolling) return;

		if (this.isWallHanging) {
			const pressingTowardPlatform =
				(this.wallOnLeft && commands.moveLeft) ||
				(!this.wallOnLeft && commands.moveRight);

			const pressingAwayFromPlatform =
				(this.wallOnLeft && commands.moveRight) ||
				(!this.wallOnLeft && commands.moveLeft);

			const holdingUp = commands.holdingUp;

			if (holdingUp && pressingTowardPlatform) {
				this.wallClimb();
				return;
			} else if (holdingUp && pressingAwayFromPlatform) {
				this.wallJump();
				return;
			} else if (pressingAwayFromPlatform && !holdingUp) {
				this.wallJump();
				return;
			} else if (commands.crouch) {
				this.dropFromHang();
				return;
			}
			return;
		}

		if (this.isWallSliding) {
			if (commands.jump) {
				this.wallJump();
				return;
			}
		}

		if (commands.crouch && this.isGrounded) {
			this.setState(KnightState.CROUCHING);
		} else {
			this.clearState(KnightState.CROUCHING);
		}

		if (commands.roll && this.isGrounded && !this.isAttacking) {
			this.roll();
			return;
		}

		this.processMovement(commands, dt);

		if (commands.jump && this.isGrounded && !this.isAttacking) {
			this.jump();
		}

		if (commands.attack && !this.isAttacking) {
			this.attack();
		}
	}

	private processMovement(commands: KnightCommands, dt: number): void {
		const crouchSpeedMultiplier = 0.4;
		const attackSpeedMultiplier = 0.3;

		let speedMultiplier = 1.0;
		if (this.isAttacking) {
			speedMultiplier = attackSpeedMultiplier;
		} else if (this.isCrouching) {
			speedMultiplier = crouchSpeedMultiplier;
		}

		const acceleration = GAME_CONFIG.acceleration * speedMultiplier;
		const deceleration = GAME_CONFIG.deceleration;
		const maxSpeed = GAME_CONFIG.maxSpeed * speedMultiplier;

		let vx = this.vx;

		if (commands.moveLeft && !commands.moveRight) {
			if (
				this.facingRight &&
				this.isGrounded &&
				Math.abs(vx) > 100 &&
				!this.isTurning &&
				!this.isAttacking &&
				!this.isRolling
			) {
				this.startTurnAround(false);
			} else if (!this.isTurning) {
				this.clearState(KnightState.FACING_RIGHT);
			}
			vx -= acceleration * dt;
		} else if (commands.moveRight && !commands.moveLeft) {
			if (
				!this.facingRight &&
				this.isGrounded &&
				Math.abs(vx) > 100 &&
				!this.isTurning &&
				!this.isAttacking &&
				!this.isRolling
			) {
				this.startTurnAround(true);
			} else if (!this.isTurning) {
				this.setState(KnightState.FACING_RIGHT);
			}
			vx += acceleration * dt;
		} else {
			if (this.isGrounded) {
				if (vx > 0) {
					vx = Math.max(0, vx - deceleration * dt);
				} else if (vx < 0) {
					vx = Math.min(0, vx + deceleration * dt);
				}
			} else {
				if (vx > 0) {
					vx = Math.max(0, vx - deceleration * 0.3 * dt);
				} else if (vx < 0) {
					vx = Math.min(0, vx + deceleration * 0.3 * dt);
				}
			}
		}

		vx = Phaser.Math.Clamp(vx, -maxSpeed, maxSpeed);
		this.vx = vx;
	}

	private jump(): void {
		this.vy = GAME_CONFIG.jumpForce;
		this.clearState(KnightState.GROUNDED);
		this.playAnim(KnightAnim.JUMP);
	}

	wallJump(): void {
		const wallJumpForce = GAME_CONFIG.jumpForce * 0.9;
		const wallKickForce = 350;

		this.vy = wallJumpForce;

		if (this.wallOnLeft) {
			this.vx = wallKickForce;
			this.setState(KnightState.FACING_RIGHT);
		} else {
			this.vx = -wallKickForce;
			this.clearState(KnightState.FACING_RIGHT);
		}

		this.clearState(KnightState.WALL_SLIDING);
		this.clearState(KnightState.WALL_HANGING);
		this.clearState(KnightState.WALL_LEFT);
		this.playAnim(KnightAnim.JUMP);
	}

	dropFromHang(): void {
		this.dropStartTime = Date.now();

		this.clearState(KnightState.WALL_HANGING);
		this.clearState(KnightState.WALL_SLIDING);
		this.clearState(KnightState.WALL_LEFT);

		this.vy = 50;

		if (this.wallOnLeft) {
			this.vx = 30;
		} else {
			this.vx = -30;
		}

		this.playAnim(KnightAnim.FALL);
	}

	wallClimb(): void {
		const climbUpForce = -300;
		const climbForwardForce = 200;

		this.vy = climbUpForce;

		if (this.wallOnLeft) {
			this.vx = -climbForwardForce;
			this.clearState(KnightState.FACING_RIGHT);
		} else {
			this.vx = climbForwardForce;
			this.setState(KnightState.FACING_RIGHT);
		}

		this.y -= 20;

		this.clearState(KnightState.WALL_SLIDING);
		this.clearState(KnightState.WALL_HANGING);
		this.clearState(KnightState.WALL_LEFT);
		this.playAnim(KnightAnim.WALL_CLIMB);

		this.climbStartTime = Date.now();
	}

	isRecentlyClimbed(): boolean {
		return Date.now() - this.climbStartTime < 300;
	}

	isRecentlyDropped(): boolean {
		return Date.now() - this.dropStartTime < 400;
	}

	private attack(): void {
		const now = Date.now();
		if (now - this.lastAttackEndTime < Knight.COMBO_WINDOW) {
			this.comboStage = (this.comboStage + 1) % 3;
		} else {
			this.comboStage = 0;
		}
		this.setState(KnightState.ATTACKING);
		this.attackStartTime = now;
		this.playAnim(KnightAnim.ATTACK, true);
	}

	get attackComboStage(): number {
		return this.comboStage;
	}

	private roll(): void {
		this.setState(KnightState.ROLLING);
		this.setState(KnightState.INVULNERABLE);
		this.rollStartTime = Date.now();
		this.vx = this.facingRight ? Knight.ROLL_SPEED : -Knight.ROLL_SPEED;
		this.playAnim(KnightAnim.ROLL);
	}

	private startTurnAround(facingRight: boolean): void {
		this.setState(KnightState.TURNING);
		this.playAnim(KnightAnim.TURN);
		if (facingRight) {
			this.setState(KnightState.FACING_RIGHT);
		} else {
			this.clearState(KnightState.FACING_RIGHT);
		}
	}

	onAttackComplete(): void {
		this.lastAttackEndTime = Date.now();
		this.clearState(KnightState.ATTACKING);
		this.playAnim(KnightAnim.IDLE, true);
	}

	onRollComplete(): void {
		this.clearState(KnightState.ROLLING);
		this.clearState(KnightState.INVULNERABLE);
		this.clearState(KnightState.TURNING);
		const transitionSpeed = GAME_CONFIG.maxSpeed * 0.5;
		if (this.vx > transitionSpeed) {
			this.vx = transitionSpeed;
		} else if (this.vx < -transitionSpeed) {
			this.vx = -transitionSpeed;
		}
		this.playAnim(KnightAnim.IDLE, true);
	}

	onTurnComplete(): void {
		this.clearState(KnightState.TURNING);
	}

	startGrapple(
		targetX: number,
		targetY: number,
		platformEid: number | null,
	): boolean {
		const dx = targetX - this.x;
		const dy = targetY - this.y;
		const distance = Math.sqrt(dx * dx + dy * dy);

		if (distance > GAME_CONFIG.grappleMaxDistance) {
			return false;
		}

		const angle = Math.atan2(this.y - targetY, this.x - targetX);
		const tangentVel =
			-this.vx * Math.sin(angle) + this.vy * Math.cos(angle);
		const angularVel = tangentVel / distance;

		this.grapple = {
			active: true,
			targetX,
			targetY,
			targetPlatformEid: platformEid,
			ropeLength: distance,
			angle,
			angularVelocity: angularVel,
		};

		this.clearState(KnightState.GROUNDED);
		this.setState(KnightState.SWINGING);
		this.playAnim(KnightAnim.SWING);

		return true;
	}

	releaseGrapple(): void {
		if (!this.grapple.active) return;

		const tangentSpeed =
			this.grapple.angularVelocity * this.grapple.ropeLength;
		const vx = -tangentSpeed * Math.sin(this.grapple.angle);
		const vy = tangentSpeed * Math.cos(this.grapple.angle);

		const boostMultiplier = 1.3;
		this.vx = vx * boostMultiplier;

		if (vy < 0) {
			this.vy = vy * boostMultiplier - 100;
		} else {
			this.vy = vy;
		}

		this.grapple.active = false;
		this.grapple.targetPlatformEid = null;
		this.clearState(KnightState.SWINGING);
	}

	updateGrapplePhysics(dt: number, groundY: number): void {
		if (!this.grapple.active) return;

		const gravity = GAME_CONFIG.gravity;
		const gravityAccel =
			(gravity / this.grapple.ropeLength) * Math.cos(this.grapple.angle);

		this.grapple.angularVelocity += gravityAccel * dt;
		this.grapple.angularVelocity *= 0.995;
		this.grapple.angle += this.grapple.angularVelocity * dt;

		const newX =
			this.grapple.targetX +
			Math.cos(this.grapple.angle) * this.grapple.ropeLength;
		const newY =
			this.grapple.targetY +
			Math.sin(this.grapple.angle) * this.grapple.ropeLength;

		this.x = newX;
		this.y = newY;

		if (this.grapple.angularVelocity < 0) {
			this.clearState(KnightState.FACING_RIGHT);
		} else {
			this.setState(KnightState.FACING_RIGHT);
		}

		const groundLevel = groundY - KNIGHT_HITBOX.height / 2;
		if (this.y >= groundLevel) {
			this.y = groundLevel;
			this.setState(KnightState.GROUNDED);
			this.releaseGrapple();
		}
	}

	updatePhysics(dt: number): void {
		if (this.grapple.active) return;

		if (this.isWallHanging) {
			this.vx = 0;
			this.vy = 0;
			return;
		}

		if (!this.isGrounded) {
			this.vy += GAME_CONFIG.gravity * dt;
		}

		this.x += this.vx * dt;
		this.y += this.vy * dt;

		const hitboxHeight = this.currentHitbox.height;
		if (this.y < hitboxHeight / 2) {
			this.y = hitboxHeight / 2;
			this.vy = 0;
		}
	}

	playAnim(anim: number, force: boolean = false): void {
		if (!force && !this.setAnim(anim)) return;
		if (!this.sprite) return;

		if (force) {
			this._state = (this._state & ~KnightAnim.MASK) | anim;
		}

		let animKey: string | undefined;
		switch (anim) {
			case KnightAnim.IDLE:
				animKey = KNIGHT_ANIMATIONS.idle.key;
				break;
			case KnightAnim.RUN:
				animKey = KNIGHT_ANIMATIONS.run.key;
				break;
			case KnightAnim.JUMP:
				animKey = KNIGHT_ANIMATIONS.jump.key;
				break;
			case KnightAnim.JUMP_FALL_TRANSITION:
				animKey = KNIGHT_ANIMATIONS.jumpFallTransition.key;
				break;
			case KnightAnim.FALL:
				animKey = KNIGHT_ANIMATIONS.fall.key;
				break;
			case KnightAnim.SWING:
				animKey = KNIGHT_ANIMATIONS.wallSlide.key;
				break;
			case KnightAnim.CROUCH:
				animKey = KNIGHT_ANIMATIONS.crouch.key;
				break;
			case KnightAnim.CROUCH_WALK:
				animKey = KNIGHT_ANIMATIONS.crouchWalk.key;
				break;
			case KnightAnim.ATTACK:
				animKey =
					this.comboStage === 2
						? KNIGHT_ANIMATIONS.attackCombo.key
						: this.comboStage === 1
							? KNIGHT_ANIMATIONS.attack2.key
							: KNIGHT_ANIMATIONS.attack1.key;
				break;
			case KnightAnim.TURN:
				animKey = KNIGHT_ANIMATIONS.turnAround.key;
				break;
			case KnightAnim.ROLL:
				animKey = KNIGHT_ANIMATIONS.roll.key;
				break;
			case KnightAnim.DEATH:
				animKey = KNIGHT_ANIMATIONS.death.key;
				break;
			case KnightAnim.WALL_SLIDE:
				animKey = KNIGHT_ANIMATIONS.wallSlide.key;
				break;
			case KnightAnim.WALL_CLIMB:
				animKey = KNIGHT_ANIMATIONS.wallClimb.key;
				break;
			case KnightAnim.WALL_HANG:
				animKey = KNIGHT_ANIMATIONS.wallHang.key;
				break;
		}

		if (animKey && this.sprite.anims.currentAnim?.key !== animKey) {
			this.sprite.play(animKey);
		}
	}

	updateAnimation(): void {
		if (this.isDead) return;
		if (this.grapple.active) return;

		if (this.sprite) {
			this.sprite.setFlipX(!this.facingRight);
		}

		if (this.isRolling) {
			if (Date.now() - this.rollStartTime > Knight.ROLL_DURATION) {
				this.onRollComplete();
			} else {
				return;
			}
		}

		if (this.isAttacking) {
			const duration = Knight.ATTACK_DURATIONS[this.comboStage] ?? 400;
			if (Date.now() - this.attackStartTime > duration) {
				this.onAttackComplete();
			} else {
				return;
			}
		}

		if (this.isTurning && !this.isGrounded) {
			this.clearState(KnightState.TURNING);
		}

		if (this.isTurning) return;

		if (this.isGrounded) {
			if (this.isCrouching) {
				const isCurrentlyCrouchWalking =
					this.currentAnim === KnightAnim.CROUCH_WALK;
				const shouldCrouchWalk = isCurrentlyCrouchWalking
					? Math.abs(this.vx) > 10
					: Math.abs(this.vx) > 30;
				if (shouldCrouchWalk) {
					this.playAnim(KnightAnim.CROUCH_WALK);
				} else {
					this.playAnim(KnightAnim.CROUCH);
				}
			} else {
				const isCurrentlyRunning = this.currentAnim === KnightAnim.RUN;
				const shouldRun = isCurrentlyRunning
					? Math.abs(this.vx) > 10
					: Math.abs(this.vx) > 30;
				if (shouldRun) {
					this.playAnim(KnightAnim.RUN);
				} else {
					this.playAnim(KnightAnim.IDLE);
				}
			}
		} else if (this.isWallHanging) {
			this.playAnim(KnightAnim.WALL_HANG);
			if (this.sprite) {
				this.sprite.setFlipX(this.wallOnLeft);
			}
		} else if (this.isWallSliding) {
			this.playAnim(KnightAnim.WALL_SLIDE);
			if (this.sprite) {
				this.sprite.setFlipX(!this.wallOnLeft);
			}
		} else {
			if (this.vy < -50) {
				this.playAnim(KnightAnim.JUMP);
			} else if (this.vy >= -50 && this.vy <= 50) {
				this.playAnim(KnightAnim.JUMP_FALL_TRANSITION);
			} else if (this.vy > 50) {
				this.playAnim(KnightAnim.FALL);
			}
		}
	}

	syncVisuals(smoothing: number = 0.85): void {
		this.visualX = Phaser.Math.Linear(this.visualX, this.x, smoothing);
		this.visualY = Phaser.Math.Linear(this.visualY, this.y, smoothing);

		const hitbox = this.currentHitbox;
		const hitboxYOffset = this.hitboxYOffset;

		const spriteY =
			this.visualY +
			hitboxYOffset -
			(KNIGHT_FEET_OFFSET - hitbox.height / 2);
		const xOffset = this.facingRight ? 4 : -4;

		if (this.sprite) {
			this.sprite.setPosition(this.visualX + xOffset, spriteY);
		}

		if (this.hitboxDebug) {
			this.hitboxDebug.setPosition(this.x, this.y + hitboxYOffset);
			this.hitboxDebug.setSize(hitbox.width, hitbox.height);
		}
	}

	die(): void {
		this.setState(KnightState.DEAD);
		this.releaseGrapple();
		this.playAnim(KnightAnim.DEATH);
	}

	reset(x: number, y: number): void {
		this._state =
			KnightState.GROUNDED | KnightState.FACING_RIGHT | KnightAnim.IDLE;
		this.x = x;
		this.y = y;
		this.vx = 0;
		this.vy = 0;
		this.visualX = x;
		this.visualY = y;
		this.grapple = createGrappleState();
		if (this.sprite) {
			this.sprite.play(KNIGHT_ANIMATIONS.idle.key);
		}
	}

	destroy(): void {
		if (this.sprite) {
			this.sprite.destroy();
			this.sprite = null;
		}
		if (this.hitboxDebug) {
			this.hitboxDebug.destroy();
			this.hitboxDebug = null;
		}
	}
}
