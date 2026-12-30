import knightIdle from './sprites/knight/_Idle.png?url';
import knightRun from './sprites/knight/_Run.png?url';
import knightJump from './sprites/knight/_Jump.png?url';
import knightFall from './sprites/knight/_Fall.png?url';
import knightJumpFallInbetween from './sprites/knight/_JumpFallInbetween.png?url';
import knightAttack from './sprites/knight/_Attack.png?url';
import knightAttack2 from './sprites/knight/_Attack2.png?url';
import knightAttackCombo2hit from './sprites/knight/_AttackCombo2hit.png?url';
import knightHit from './sprites/knight/_Hit.png?url';
import knightDeathNoMovement from './sprites/knight/_DeathNoMovement.png?url';
import knightRoll from './sprites/knight/_Roll.png?url';
import knightDash from './sprites/knight/_Dash.png?url';
import knightSlide from './sprites/knight/_Slide.png?url';
import knightWallSlide from './sprites/knight/_WallSlide.png?url';
import knightWallHang from './sprites/knight/_WallHang.png?url';
import knightWallClimb from './sprites/knight/_WallClimb.png?url';
import knightCrouchFull from './sprites/knight/_CrouchFull.png?url';
import knightCrouchWalk from './sprites/knight/_CrouchWalk.png?url';
import knightCrouchAttack from './sprites/knight/_CrouchAttack.png?url';
import knightTurnAround from './sprites/knight/_TurnAround.png?url';
import parallax10Sky from './sprites/parallax/10_Sky.png?url';
import parallax09Forest from './sprites/parallax/09_Forest.png?url';
import parallax08Forest from './sprites/parallax/08_Forest.png?url';
import parallax07Forest from './sprites/parallax/07_Forest.png?url';
import parallax06Forest from './sprites/parallax/06_Forest.png?url';
import parallax05Particles from './sprites/parallax/05_Particles.png?url';
import parallax04Forest from './sprites/parallax/04_Forest.png?url';
import parallax03Particles from './sprites/parallax/03_Particles.png?url';
import parallax02Bushes from './sprites/parallax/02_Bushes.png?url';
import parallax01Mist from './sprites/parallax/01_Mist.png?url';

// ============================================================================
// Knight Sprite Configuration
// ============================================================================

// Scale factor for knight sprites to match background proportions
export const KNIGHT_SCALE = 2.5;

// Frame size for all knight sprites (each frame is 120x80 - width x height)
// The canvas was kept larger with padding to be consistent across all animations
export const KNIGHT_FRAME = {
	width: 120,
	height: 80,
} as const;

// Actual character hitbox (smaller than canvas, fits the knight sprite)
// Values are scaled by KNIGHT_SCALE
export const KNIGHT_HITBOX = {
	width: 28 * KNIGHT_SCALE,
	height: 42 * KNIGHT_SCALE,
} as const;

// Reduced hitbox when crouching (shorter height)
// Values are scaled by KNIGHT_SCALE
export const KNIGHT_CROUCH_HITBOX = {
	width: 28 * KNIGHT_SCALE,
	height: 26 * KNIGHT_SCALE,
} as const;

// Reduced hitbox when wall hanging (compact to fit near platform edge)
// Values are scaled by KNIGHT_SCALE
export const KNIGHT_HANG_HITBOX = {
	width: 24 * KNIGHT_SCALE,
	height: 30 * KNIGHT_SCALE,
} as const;

// Vertical offset from frame center to character's feet
// Used to align sprite visually with the physics hitbox
// Frame is 80px tall. Tuned to center sprite in hitbox.
// Higher value = sprite moves UP relative to hitbox
// Scaled by KNIGHT_SCALE
export const KNIGHT_FEET_OFFSET = 42 * KNIGHT_SCALE;

// Sword attack hitbox (extends from knight's body when attacking)
// This is the additional reach of the sword beyond the body hitbox
// Values are scaled by KNIGHT_SCALE
export const KNIGHT_SWORD_HITBOX = {
	width: 45 * KNIGHT_SCALE, // Horizontal reach of sword
	height: 30 * KNIGHT_SCALE, // Vertical height of sword swing
	offsetX: 20 * KNIGHT_SCALE, // How far forward the sword hitbox starts from knight center
	offsetY: -5 * KNIGHT_SCALE, // Slight upward offset for sword swing
} as const;

// Animation definitions with frame counts and speeds
// All sprites are horizontal strips: width = frames * 120, height = 80
export const KNIGHT_ANIMATIONS = {
	idle: {
		key: 'knight-idle',
		path: knightIdle,
		frames: 10,
		frameRate: 10,
		repeat: -1,
	},
	run: {
		key: 'knight-run',
		path: knightRun,
		frames: 10,
		frameRate: 12,
		repeat: -1,
	},
	jump: {
		key: 'knight-jump',
		path: knightJump,
		frames: 3,
		frameRate: 10,
		repeat: 0,
	},
	fall: {
		key: 'knight-fall',
		path: knightFall,
		frames: 3,
		frameRate: 10,
		repeat: -1,
	},
	jumpFallTransition: {
		key: 'knight-jump-fall',
		path: knightJumpFallInbetween,
		frames: 2,
		frameRate: 10,
		repeat: 0,
	},
	attack1: {
		key: 'knight-attack1',
		path: knightAttack,
		frames: 4,
		frameRate: 12,
		repeat: 0,
	},
	attack2: {
		key: 'knight-attack2',
		path: knightAttack2,
		frames: 6,
		frameRate: 12,
		repeat: 0,
	},
	attackCombo: {
		key: 'knight-attack-combo',
		path: knightAttackCombo2hit,
		frames: 10,
		frameRate: 14,
		repeat: 0,
	},
	hit: {
		key: 'knight-hit',
		path: knightHit,
		frames: 1,
		frameRate: 10,
		repeat: 0,
	},
	death: {
		key: 'knight-death',
		path: knightDeathNoMovement,
		frames: 10,
		frameRate: 10,
		repeat: 0,
	},
	roll: {
		key: 'knight-roll',
		path: knightRoll,
		frames: 12,
		frameRate: 17, // 12 frames at 17fps = ~700ms
		repeat: 0,
	},
	dash: {
		key: 'knight-dash',
		path: knightDash,
		frames: 2,
		frameRate: 10,
		repeat: 0,
	},
	slide: {
		key: 'knight-slide',
		path: knightSlide,
		frames: 2,
		frameRate: 10,
		repeat: -1,
	},
	wallSlide: {
		key: 'knight-wall-slide',
		path: knightWallSlide,
		frames: 3,
		frameRate: 8,
		repeat: -1,
	},
	wallHang: {
		key: 'knight-wall-hang',
		path: knightWallHang,
		frames: 1,
		frameRate: 10,
		repeat: -1,
	},
	wallClimb: {
		key: 'knight-wall-climb',
		path: knightWallClimb,
		frames: 7,
		frameRate: 10,
		repeat: -1,
	},
	crouch: {
		key: 'knight-crouch',
		path: knightCrouchFull,
		frames: 3,
		frameRate: 12,
		repeat: 0,
	},
	crouchWalk: {
		key: 'knight-crouch-walk',
		path: knightCrouchWalk,
		frames: 8,
		frameRate: 10,
		repeat: -1,
	},
	crouchAttack: {
		key: 'knight-crouch-attack',
		path: knightCrouchAttack,
		frames: 4,
		frameRate: 12,
		repeat: 0,
	},
	turnAround: {
		key: 'knight-turn',
		path: knightTurnAround,
		frames: 3,
		frameRate: 15,
		repeat: 0,
	},
} as const;

export type KnightAnimationKey = keyof typeof KNIGHT_ANIMATIONS;

// ============================================================================
// Parallax Background Configuration
// ============================================================================

// Parallax layers ordered from back (sky) to front (mist)
// Lower speedFactor = slower movement = appears further away
// Layer 10 (Sky) is furthest back, Layer 01 (Mist) is closest to camera
export const PARALLAX_LAYERS = [
	{
		key: 'parallax-sky',
		path: parallax10Sky,
		speedFactor: 0.0,
	},
	{
		key: 'parallax-forest-far',
		path: parallax09Forest,
		speedFactor: 0.1,
	},
	{
		key: 'parallax-forest-mid-far',
		path: parallax08Forest,
		speedFactor: 0.2,
	},
	{
		key: 'parallax-forest-mid',
		path: parallax07Forest,
		speedFactor: 0.3,
	},
	{
		key: 'parallax-forest-close',
		path: parallax06Forest,
		speedFactor: 0.4,
	},
	{
		key: 'parallax-particles-back',
		path: parallax05Particles,
		speedFactor: 0.45,
	},
	{
		key: 'parallax-forest-front',
		path: parallax04Forest,
		speedFactor: 0.5,
	},
	{
		key: 'parallax-particles-front',
		path: parallax03Particles,
		speedFactor: 0.6,
	},
	{
		key: 'parallax-bushes',
		path: parallax02Bushes,
		speedFactor: 0.7,
	},
	{
		key: 'parallax-mist',
		path: parallax01Mist,
		speedFactor: 0.8,
	},
] as const;

// Original image dimensions
export const PARALLAX_DIMENSIONS = {
	width: 1920,
	height: 1080,
} as const;
