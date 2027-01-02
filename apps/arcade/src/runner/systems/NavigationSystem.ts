import { getComponents, getPlatforms, type GameWorld } from '../ecs';
import { KNIGHT_HITBOX } from '../sprites';
import { GAME_CONFIG } from '../config';

export interface PathStep {
	x: number;
	y: number;
	action: 'walk' | 'jump' | 'fall';
}

export class NavigationSystem {
	private world: GameWorld;
	private groundY: number = 0;
	private groundBreakX: number = 0;

	private cachedPlatforms: Array<{
		eid: number;
		x: number;
		y: number;
		width: number;
	}> = [];
	private lastCacheTime: number = 0;
	private cacheInterval: number = 500;

	constructor(world: GameWorld) {
		this.world = world;
	}

	updateGroundState(groundY: number, groundBreakX: number): void {
		this.groundY = groundY;
		this.groundBreakX = groundBreakX;
	}

	findPath(
		fromX: number,
		fromY: number,
		toX: number,
		toY: number,
		time: number,
	): PathStep[] {
		if (time - this.lastCacheTime > this.cacheInterval) {
			this.rebuildPlatformCache();
			this.lastCacheTime = time;
		}

		const steps: PathStep[] = [];

		const dx = toX - fromX;
		const dy = toY - fromY;
		const horizontalDist = Math.abs(dx);

		const onGround = fromY >= this.groundY - KNIGHT_HITBOX.height / 2 - 10;
		const targetOnGround =
			toY >= this.groundY - KNIGHT_HITBOX.height / 2 - 10;

		if (
			onGround &&
			targetOnGround &&
			fromX > this.groundBreakX &&
			toX > this.groundBreakX
		) {
			steps.push({
				x: toX,
				y: this.groundY - KNIGHT_HITBOX.height / 2,
				action: 'walk',
			});
			return steps;
		}

		if (dy < -30) {
			const reachablePlatform = this.findReachablePlatformTowards(
				fromX,
				fromY,
				toX,
				toY,
			);
			if (reachablePlatform) {
				steps.push({
					x: reachablePlatform.x,
					y: reachablePlatform.y - KNIGHT_HITBOX.height / 2,
					action: 'jump',
				});
			}
		}

		if (horizontalDist > 10) {
			steps.push({ x: toX, y: fromY, action: 'walk' });
		}

		return steps;
	}

	getMovementTowards(
		knightX: number,
		knightY: number,
		targetX: number,
		targetY: number,
		targetIsGrounded: boolean,
		isGrounded: boolean,
		_time: number,
	): { moveLeft: boolean; moveRight: boolean; jump: boolean } {
		const result = { moveLeft: false, moveRight: false, jump: false };

		const dx = targetX - knightX;
		const dy = targetY - knightY;
		const horizontalDist = Math.abs(dx);

		if (horizontalDist > 30) {
			if (dx > 0) {
				result.moveRight = true;
			} else {
				result.moveLeft = true;
			}
		}

		if (isGrounded) {
			if (targetIsGrounded && dy < -80) {
				const platformAhead = this.findPlatformInDirection(
					knightX,
					knightY,
					dx > 0 ? 1 : -1,
				);
				if (platformAhead && platformAhead.y < knightY - 30) {
					result.jump = true;
				}
			}

			const lookAheadDist = dx > 0 ? 80 : -80;
			const futureX = knightX + lookAheadDist;
			if (
				futureX <= this.groundBreakX + 50 &&
				futureX > this.groundBreakX - 100
			) {
				result.jump = true;
			}

		}

		return result;
	}

	private rebuildPlatformCache(): void {
		const { Position, Platform } = getComponents(this.world);
		const platforms = getPlatforms(this.world);

		this.cachedPlatforms = [];
		for (const eid of platforms) {
			this.cachedPlatforms.push({
				eid,
				x: Position.x[eid],
				y: Position.y[eid],
				width: Platform.width[eid],
			});
		}
	}

	private findReachablePlatformTowards(
		fromX: number,
		fromY: number,
		toX: number,
		toY: number,
	): { x: number; y: number } | null {
		const jumpHeight = Math.abs(GAME_CONFIG.jumpForce) * 0.4;
		const maxJumpDist = 200;

		let bestPlatform: { x: number; y: number } | null = null;
		let bestScore = Infinity;

		for (const plat of this.cachedPlatforms) {
			const platTop = plat.y - 12;
			const heightDiff = fromY - platTop;

			if (heightDiff < 0 || heightDiff > jumpHeight) continue;

			const horizDist = Math.abs(plat.x - fromX);
			if (horizDist > maxJumpDist) continue;

			const distToTarget = Math.sqrt(
				Math.pow(plat.x - toX, 2) + Math.pow(platTop - toY, 2),
			);

			if (distToTarget < bestScore) {
				bestScore = distToTarget;
				bestPlatform = { x: plat.x, y: platTop };
			}
		}

		return bestPlatform;
	}

	private findPlatformInDirection(
		fromX: number,
		_fromY: number,
		direction: number,
	): { x: number; y: number; width: number } | null {
		const searchDist = 200;

		for (const plat of this.cachedPlatforms) {
			const dx = plat.x - fromX;

			if (direction > 0 && dx > 0 && dx < searchDist) {
				return plat;
			} else if (direction < 0 && dx < 0 && dx > -searchDist) {
				return plat;
			}
		}

		return null;
	}

	isPositionSafe(x: number, y: number): boolean {
		if (x > this.groundBreakX && y >= this.groundY - KNIGHT_HITBOX.height) {
			return true;
		}

		for (const plat of this.cachedPlatforms) {
			const platTop = plat.y - 12;
			const platLeft = plat.x - plat.width / 2;
			const platRight = plat.x + plat.width / 2;

			if (x >= platLeft && x <= platRight && Math.abs(y - platTop) < 20) {
				return true;
			}
		}

		return false;
	}
}
