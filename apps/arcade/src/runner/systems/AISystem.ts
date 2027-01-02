import { Knight, type KnightCommands, emptyCommands } from '../entities/Knight';
import {
	getComponents,
	getPlatforms,
	getEnemies,
	type GameWorld,
} from '../ecs';
import { NavigationSystem } from './NavigationSystem';

export enum AIBehavior {
	FOLLOW_PLAYER,
	PATROL,
	AGGRESSIVE,
}

export interface AIConfig {
	behavior: AIBehavior;
	followDistance: number;
	minDistanceFromPlayer: number;
	attackRange: number;
	enemySearchRange: number;
	grappleChance: number;
	rollChance: number;
	rollCooldown: number;
	combatPriority: number;
}

const defaultAIConfig: AIConfig = {
	behavior: AIBehavior.FOLLOW_PLAYER,
	followDistance: 150,
	minDistanceFromPlayer: 80,
	attackRange: 100,
	enemySearchRange: 300,
	grappleChance: 0.4,
	rollChance: 0.4,
	rollCooldown: 2000,
	combatPriority: 0.7,
};

interface AIState {
	lastMoveDirection: -1 | 0 | 1;
	isChasing: boolean;
	lastRollTime: number;
	lastGrappleTime: number;
	obstacleAhead: 'none' | 'low' | 'high' | 'blocking';
	currentTarget: { x: number; y: number; eid: number } | null;
	lastTargetUpdateTime: number;
	combatMode: boolean;
	preferredSide: 'left' | 'right' | 'any';
	tacticalPlatformEid: number | null;
}

export class AISystem {
	private world: GameWorld;
	private aiStates: Map<number, AIState> = new Map();
	private configs: Map<number, AIConfig> = new Map();
	private navigation: NavigationSystem;

	constructor(world: GameWorld) {
		this.world = world;
		this.navigation = new NavigationSystem(world);
	}

	updateGroundState(groundY: number, groundBreakX: number): void {
		this.navigation.updateGroundState(groundY, groundBreakX);
	}

	registerKnight(knight: Knight, config: Partial<AIConfig> = {}): void {
		const fullConfig = { ...defaultAIConfig, ...config };
		this.configs.set(knight.eid, fullConfig);

		const existingAllies = this.aiStates.size;
		const preferredSide = existingAllies % 2 === 0 ? 'left' : 'right';

		this.aiStates.set(knight.eid, {
			lastMoveDirection: 0,
			isChasing: false,
			lastRollTime: 0,
			lastGrappleTime: 0,
			obstacleAhead: 'none',
			currentTarget: null,
			lastTargetUpdateTime: 0,
			combatMode: false,
			preferredSide: preferredSide as 'left' | 'right',
			tacticalPlatformEid: null,
		});
	}

	unregisterKnight(knight: Knight): void {
		this.configs.delete(knight.eid);
		this.aiStates.delete(knight.eid);
	}

	getCommands(
		knight: Knight,
		playerKnight: Knight | null,
		time: number,
	): KnightCommands {
		const config = this.configs.get(knight.eid);
		const state = this.aiStates.get(knight.eid);

		if (!config || !state) {
			return { ...emptyCommands };
		}

		const commands: KnightCommands = { ...emptyCommands };

		state.obstacleAhead = this.detectObstacleAhead(
			knight,
			state.lastMoveDirection,
		);

		switch (config.behavior) {
			case AIBehavior.FOLLOW_PLAYER:
				this.processFollowBehavior(
					knight,
					playerKnight,
					config,
					state,
					commands,
					time,
				);
				break;
			case AIBehavior.PATROL:
				this.processPatrolBehavior(knight, config, state, commands);
				break;
			case AIBehavior.AGGRESSIVE:
				this.processAggressiveBehavior(
					knight,
					playerKnight,
					config,
					state,
					commands,
					time,
				);
				break;
		}

		this.handleObstacleAvoidance(knight, config, state, commands, time);

		this.checkForGrappleOpportunity(
			knight,
			playerKnight,
			config,
			state,
			commands,
			time,
		);

		this.checkForEnemies(knight, config, state, commands, time);

		return commands;
	}

	private processFollowBehavior(
		knight: Knight,
		playerKnight: Knight | null,
		config: AIConfig,
		state: AIState,
		commands: KnightCommands,
		time: number,
	): void {
		if (!playerKnight) return;

		const dx = playerKnight.x - knight.x;
		const distance = Math.abs(dx);

		const hasEnemy = state.currentTarget !== null;

		if (hasEnemy && state.combatMode) {
			this.processCombatPositioning(
				knight,
				playerKnight,
				config,
				state,
				commands,
				time,
			);
			return;
		}

		let idealOffsetX = config.followDistance;
		if (state.preferredSide === 'left') {
			idealOffsetX = -config.followDistance;
		} else if (state.preferredSide === 'right') {
			idealOffsetX = config.followDistance;
		}

		const idealX = playerKnight.x + idealOffsetX;
		const dxToIdeal = idealX - knight.x;
		const distToIdeal = Math.abs(dxToIdeal);

		const tooClose = distance < config.minDistanceFromPlayer;

		if (tooClose) {
			const backOffDirection = dx > 0 ? -1 : 1;
			state.lastMoveDirection = backOffDirection as -1 | 1;

			if (backOffDirection > 0) {
				commands.moveRight = true;
			} else {
				commands.moveLeft = true;
			}
			state.isChasing = false;
			return;
		}

		const startMoveDistance = 40;
		const stopMoveDistance = 20;

		if (distToIdeal > startMoveDistance) {
			state.isChasing = true;
		} else if (distToIdeal < stopMoveDistance) {
			state.isChasing = false;
		}

		if (state.isChasing) {
			const moveDirection = dxToIdeal > 0 ? 1 : -1;
			state.lastMoveDirection = moveDirection;

			if (moveDirection > 0) {
				commands.moveRight = true;
			} else {
				commands.moveLeft = true;
			}

			if (knight.isGrounded && playerKnight.isGrounded) {
				const dy = playerKnight.y - knight.y;
				if (dy < -60) {
					const movement = this.navigation.getMovementTowards(
						knight.x,
						knight.y,
						playerKnight.x,
						playerKnight.y,
						true,
						true,
						time,
					);
					commands.jump = movement.jump;
				}
			}

			if (knight.isGrounded) {
				const lookAhead = state.lastMoveDirection * 80;
				const futureX = knight.x + lookAhead;
				const groundBreakX = this.navigation['groundBreakX'];
				if (
					futureX <= groundBreakX + 50 &&
					futureX > groundBreakX - 100
				) {
					commands.jump = true;
				}
			}
		} else {
			state.lastMoveDirection = 0;
		}
	}

	private processCombatPositioning(
		knight: Knight,
		playerKnight: Knight | null,
		config: AIConfig,
		state: AIState,
		commands: KnightCommands,
		_time: number,
	): void {
		const target = state.currentTarget;
		if (!target) {
			state.combatMode = false;
			return;
		}

		const dxToTarget = target.x - knight.x;
		const dyToTarget = target.y - knight.y;
		const distToTarget = Math.abs(dxToTarget);

		if (state.tacticalPlatformEid !== null && !knight.isGrounded) {
			return;
		}

		if (dyToTarget < -80 && knight.isGrounded) {
			const platform = this.findTacticalPlatform(knight, target);
			if (platform) {
				state.tacticalPlatformEid = platform.eid;
			}
		}

		const playerDx = playerKnight ? playerKnight.x - knight.x : 0;
		const playerDist = Math.abs(playerDx);

		const playerBetweenUsAndEnemy =
			playerKnight &&
			((dxToTarget > 0 && playerDx > 0 && playerDx < dxToTarget) ||
				(dxToTarget < 0 &&
					playerDx < 0 &&
					Math.abs(playerDx) < distToTarget));

		if (
			playerBetweenUsAndEnemy &&
			playerDist < config.minDistanceFromPlayer * 2
		) {
			const flankDirection = playerDx > 0 ? -1 : 1;
			state.lastMoveDirection = flankDirection as -1 | 1;
			if (flankDirection > 0) {
				commands.moveRight = true;
			} else {
				commands.moveLeft = true;
			}
			return;
		}

		if (distToTarget > config.attackRange) {
			const moveDirection = dxToTarget > 0 ? 1 : -1;
			state.lastMoveDirection = moveDirection;

			if (moveDirection > 0) {
				commands.moveRight = true;
			} else {
				commands.moveLeft = true;
			}

			if (knight.isGrounded) {
				const lookAhead = state.lastMoveDirection * 80;
				const futureX = knight.x + lookAhead;
				const groundBreakX = this.navigation['groundBreakX'];
				if (
					futureX <= groundBreakX + 50 &&
					futureX > groundBreakX - 100
				) {
					commands.jump = true;
				}
			}
		} else {
			if (!knight.isAttacking && knight.isGrounded) {
				commands.attack = true;
			}
			state.lastMoveDirection = 0;
		}
	}

	private findTacticalPlatform(
		knight: Knight,
		target: { x: number; y: number; eid: number },
	): { x: number; y: number; eid: number } | null {
		const { Position, Platform } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		let bestPlatform: { x: number; y: number; eid: number } | null = null;
		let bestScore = -Infinity;

		for (const eid of platforms) {
			const isGround = Platform.isGround[eid] === 1;
			if (isGround) continue;

			const px = Position.x[eid];
			const py = Position.y[eid];

			const distFromKnight = Math.sqrt(
				Math.pow(px - knight.x, 2) + Math.pow(py - knight.y, 2),
			);

			if (distFromKnight > 350 || distFromKnight < 50) continue;

			const heightAboveTarget = target.y - py;
			const horizontalDistToTarget = Math.abs(px - target.x);

			if (heightAboveTarget < 30) continue;
			if (horizontalDistToTarget > 200) continue;

			const score =
				heightAboveTarget * 2 -
				horizontalDistToTarget * 0.5 -
				distFromKnight * 0.3;

			if (score > bestScore) {
				bestScore = score;
				bestPlatform = { x: px, y: py, eid };
			}
		}

		return bestPlatform;
	}

	private processPatrolBehavior(
		knight: Knight,
		_config: AIConfig,
		state: AIState,
		commands: KnightCommands,
	): void {
		if (knight.facingRight) {
			commands.moveRight = true;
			state.lastMoveDirection = 1;
		} else {
			commands.moveLeft = true;
			state.lastMoveDirection = -1;
		}
	}

	private processAggressiveBehavior(
		knight: Knight,
		playerKnight: Knight | null,
		config: AIConfig,
		state: AIState,
		commands: KnightCommands,
		time: number,
	): void {
		const nearestEnemy = this.findNearestEnemy(knight);

		if (nearestEnemy) {
			const dx = nearestEnemy.x - knight.x;
			const distance = Math.abs(dx);

			if (distance > 40) {
				const moveDirection = dx > 0 ? 1 : -1;
				state.lastMoveDirection = moveDirection;
				if (moveDirection > 0) {
					commands.moveRight = true;
				} else {
					commands.moveLeft = true;
				}
			}

			if (
				distance < config.attackRange &&
				knight.isGrounded &&
				!knight.isAttacking
			) {
				commands.attack = true;
			}
		} else {
			this.processFollowBehavior(
				knight,
				playerKnight,
				config,
				state,
				commands,
				time,
			);
		}
	}

	private findNearestEnemy(
		knight: Knight,
		maxRange: number = Infinity,
	): { x: number; y: number; eid: number } | null {
		const { Position } = getComponents(this.world);
		const enemies = getEnemies(this.world);

		let nearest: { x: number; y: number; eid: number } | null = null;
		let nearestDist = Infinity;

		for (const eid of enemies) {
			const ex = Position.x[eid];
			const ey = Position.y[eid];
			const dx = ex - knight.x;
			const dy = ey - knight.y;
			const dist = Math.sqrt(dx * dx + dy * dy);

			if (dist < nearestDist && dist <= maxRange) {
				nearestDist = dist;
				nearest = { x: ex, y: ey, eid };
			}
		}

		return nearest;
	}

	private checkForEnemies(
		knight: Knight,
		config: AIConfig,
		state: AIState,
		commands: KnightCommands,
		time: number,
	): void {
		const targetUpdateInterval = 500;
		if (time - state.lastTargetUpdateTime > targetUpdateInterval) {
			const nearest = this.findNearestEnemy(
				knight,
				config.enemySearchRange,
			);
			state.currentTarget = nearest;
			state.lastTargetUpdateTime = time;

			if (nearest) {
				const distance = Math.sqrt(
					Math.pow(nearest.x - knight.x, 2) +
						Math.pow(nearest.y - knight.y, 2),
				);
				state.combatMode = distance < config.enemySearchRange;
			} else {
				state.combatMode = false;
				state.tacticalPlatformEid = null;
			}
		}

		const target = state.currentTarget;
		if (!target) return;

		const distance = Math.abs(target.x - knight.x);

		const rollDodgeRange = 60;
		if (
			distance < rollDodgeRange &&
			knight.isGrounded &&
			!knight.isRolling &&
			!knight.isAttacking
		) {
			const canRoll = time - state.lastRollTime > config.rollCooldown;
			if (canRoll && Math.random() < config.rollChance) {
				commands.roll = true;
				state.lastRollTime = time;
				return;
			}
		}

		if (distance < config.attackRange) {
			if (!knight.isAttacking && knight.isGrounded) {
				commands.attack = true;
			}
		}
	}

	shouldGrapple(
		knight: Knight,
		playerKnight: Knight | null,
	): { x: number; y: number } | null {
		const config = this.configs.get(knight.eid);
		if (!config) return null;

		if (Math.random() > config.grappleChance) return null;

		if (
			playerKnight &&
			playerKnight.isSwinging &&
			playerKnight.grapple.active
		) {
			const targetPlatform = this.findNearestPlatform(
				playerKnight.grapple.targetX,
				playerKnight.grapple.targetY,
				knight,
			);
			if (targetPlatform) {
				return targetPlatform;
			}
		}

		const { Position } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		for (const eid of platforms) {
			const px = Position.x[eid];
			const py = Position.y[eid];

			const dx = px - knight.x;
			const dy = py - knight.y;

			if (dy < -50 && Math.abs(dx) < 300 && dx > 0) {
				return { x: px, y: py };
			}
		}

		return null;
	}

	private findNearestPlatform(
		targetX: number,
		targetY: number,
		knight: Knight,
	): { x: number; y: number } | null {
		const { Position } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		let nearest: { x: number; y: number } | null = null;
		let nearestDist = Infinity;

		for (const eid of platforms) {
			const px = Position.x[eid];
			const py = Position.y[eid];

			const dx = px - targetX;
			const dy = py - targetY;
			const dist = Math.sqrt(dx * dx + dy * dy);

			const dxFromKnight = px - knight.x;
			const dyFromKnight = py - knight.y;
			const distFromKnight = Math.sqrt(
				dxFromKnight * dxFromKnight + dyFromKnight * dyFromKnight,
			);

			if (dist < nearestDist && distFromKnight < 450) {
				nearestDist = dist;
				nearest = { x: px, y: py };
			}
		}

		return nearest;
	}

	private detectObstacleAhead(
		knight: Knight,
		moveDirection: -1 | 0 | 1,
	): 'none' | 'low' | 'high' | 'blocking' {
		if (moveDirection === 0) return 'none';

		const { Position, Platform } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		const lookAhead = moveDirection * 60;
		const futureX = knight.x + lookAhead;

		const knightHeight = 105;
		const knightTop = knight.y - knightHeight / 2;
		const knightBottom = knight.y + knightHeight / 2;
		const crouchHeight = 65;

		for (const eid of platforms) {
			const isGround = Platform.isGround[eid] === 1;
			if (isGround) continue;

			const platX = Position.x[eid];
			const platY = Position.y[eid];
			const platW = Platform.width[eid];
			const platH = Platform.height[eid];

			const surfaceLeft = platX - platW / 2;
			const surfaceRight = platX + platW / 2;
			const surfaceTop = platY - platH / 2;
			const surfaceBottom = platY + platH / 2;

			const inPath =
				(moveDirection > 0 &&
					futureX > surfaceLeft &&
					knight.x < surfaceRight) ||
				(moveDirection < 0 &&
					futureX < surfaceRight &&
					knight.x > surfaceLeft);

			if (!inPath) continue;

			if (knightBottom > surfaceTop && knightTop < surfaceBottom) {
				const gapBelow = knightBottom - surfaceBottom;

				if (
					surfaceBottom < knightTop + crouchHeight &&
					gapBelow > crouchHeight
				) {
					return 'low';
				}

				if (surfaceTop < knightTop) {
					return 'high';
				}

				return 'blocking';
			}
		}

		return 'none';
	}

	private handleObstacleAvoidance(
		knight: Knight,
		_config: AIConfig,
		state: AIState,
		commands: KnightCommands,
		_time: number,
	): void {
		switch (state.obstacleAhead) {
			case 'low':
				commands.crouch = true;
				break;
			case 'high':
				if (knight.isGrounded && !knight.isAttacking) {
					commands.jump = true;
				}
				break;
			case 'blocking':
				if (knight.isGrounded && !knight.isAttacking) {
					commands.jump = true;
				}
				break;
		}
	}

	private checkForGrappleOpportunity(
		knight: Knight,
		playerKnight: Knight | null,
		config: AIConfig,
		state: AIState,
		commands: KnightCommands,
		time: number,
	): void {
		const grappleCooldown = 3000;
		if (time - state.lastGrappleTime < grappleCooldown) return;

		if (knight.grapple.active) return;

		if (state.tacticalPlatformEid !== null && state.combatMode) {
			const { Position } = getComponents(this.world);
			const platforms = getPlatforms(this.world);

			for (const eid of platforms) {
				if (eid === state.tacticalPlatformEid) {
					const px = Position.x[eid];
					const py = Position.y[eid];

					const dist = Math.sqrt(
						Math.pow(px - knight.x, 2) + Math.pow(py - knight.y, 2),
					);

					if (dist < 400 && dist > 50) {
						commands.grapple = true;
						commands.grappleTarget = {
							x: px,
							y: py,
							platformEid: eid,
						};
						state.lastGrappleTime = time;
						state.tacticalPlatformEid = null;
						return;
					}
				}
			}
			state.tacticalPlatformEid = null;
		}

		const playerIsFar =
			playerKnight && Math.abs(playerKnight.x - knight.x) > 300;
		const playerIsSwinging = playerKnight && playerKnight.isSwinging;

		if (knight.isGrounded && !playerIsFar && !playerIsSwinging) return;

		if (Math.random() > config.grappleChance) return;

		const target = this.findGrappleTarget(knight, playerKnight);

		if (target) {
			commands.grapple = true;
			commands.grappleTarget = target;
			state.lastGrappleTime = time;
		}
	}

	private findGrappleTarget(
		knight: Knight,
		playerKnight: Knight | null,
	): { x: number; y: number; platformEid: number } | null {
		const { Position, Platform } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		if (
			playerKnight &&
			playerKnight.isSwinging &&
			playerKnight.grapple.active
		) {
			for (const eid of platforms) {
				const isGround = Platform.isGround[eid] === 1;
				if (isGround) continue;

				const px = Position.x[eid];
				const py = Position.y[eid];

				const distToPlayerGrapple = Math.sqrt(
					Math.pow(px - playerKnight.grapple.targetX, 2) +
						Math.pow(py - playerKnight.grapple.targetY, 2),
				);

				const distFromKnight = Math.sqrt(
					Math.pow(px - knight.x, 2) + Math.pow(py - knight.y, 2),
				);

				if (
					distToPlayerGrapple < 150 &&
					distFromKnight < 400 &&
					distFromKnight > 50
				) {
					return { x: px, y: py, platformEid: eid };
				}
			}
		}

		let bestTarget: { x: number; y: number; platformEid: number } | null =
			null;
		let bestScore = -Infinity;

		for (const eid of platforms) {
			const isGround = Platform.isGround[eid] === 1;
			if (isGround) continue;

			const px = Position.x[eid];
			const py = Position.y[eid];

			const dx = px - knight.x;
			const dy = py - knight.y;
			const dist = Math.sqrt(dx * dx + dy * dy);

			if (dist > 400 || dist < 50) continue;

			if (dy > 50) continue;

			const score = dx * 0.5 - dy * 2;

			if (score > bestScore) {
				bestScore = score;
				bestTarget = { x: px, y: py, platformEid: eid };
			}
		}

		return bestTarget;
	}

	destroy(): void {
		this.aiStates.clear();
		this.configs.clear();
	}
}
