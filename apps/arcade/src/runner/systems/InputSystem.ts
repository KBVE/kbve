import Phaser from 'phaser';
import { type KnightCommands, emptyCommands } from '../entities/Knight';

export class InputSystem {
	private scene: Phaser.Scene;
	private cursors: Phaser.Types.Input.Keyboard.CursorKeys | null = null;
	private wasd: {
		W: Phaser.Input.Keyboard.Key;
		A: Phaser.Input.Keyboard.Key;
		S: Phaser.Input.Keyboard.Key;
		D: Phaser.Input.Keyboard.Key;
	} | null = null;
	private spaceKey: Phaser.Input.Keyboard.Key | null = null;
	private ctrlLeftKey: Phaser.Input.Keyboard.Key | null = null;
	private ctrlRightKey: Phaser.Input.Keyboard.Key | null = null;

	private prevSpaceDown: boolean = false;
	private prevUpDown: boolean = false;
	private prevWDown: boolean = false;
	private prevCtrlDown: boolean = false;

	private pointerDown: boolean = false;
	private pointerX: number = 0;
	private pointerY: number = 0;

	private onGrappleRelease: (() => void) | null = null;
	private onRestartAttempt: (() => void) | null = null;

	private readonly onTouchStart = (e: TouchEvent) => this.handleTouchStart(e);
	private readonly onTouchEnd = (e: TouchEvent) => this.handleTouchEnd(e);

	constructor(scene: Phaser.Scene) {
		this.scene = scene;
	}

	setup(): void {
		const keyboard = this.scene.input.keyboard;
		if (keyboard) {
			this.cursors = keyboard.createCursorKeys();
			this.wasd = {
				W: keyboard.addKey(Phaser.Input.Keyboard.KeyCodes.W),
				A: keyboard.addKey(Phaser.Input.Keyboard.KeyCodes.A),
				S: keyboard.addKey(Phaser.Input.Keyboard.KeyCodes.S),
				D: keyboard.addKey(Phaser.Input.Keyboard.KeyCodes.D),
			};
			this.spaceKey = keyboard.addKey(
				Phaser.Input.Keyboard.KeyCodes.SPACE,
			);
			this.ctrlLeftKey = keyboard.addKey(
				Phaser.Input.Keyboard.KeyCodes.CTRL,
			);
			this.ctrlRightKey = keyboard.addKey(
				Phaser.Input.Keyboard.KeyCodes.CTRL,
			);
		}

		this.scene.input.on('pointerdown', this.handlePointerDown, this);
		this.scene.input.on('pointerup', this.handlePointerUp, this);

		const canvas = this.scene.game.canvas;
		canvas.setAttribute('tabindex', '0');
		canvas.focus();

		canvas.addEventListener('touchstart', this.onTouchStart, {
			passive: false,
		});
		canvas.addEventListener('touchend', this.onTouchEnd, {
			passive: false,
		});
	}

	setGrappleCallback(onRelease: () => void): void {
		this.onGrappleRelease = onRelease;
	}

	setRestartCallback(onRestart: () => void): void {
		this.onRestartAttempt = onRestart;
	}

	private handlePointerDown(pointer: Phaser.Input.Pointer): void {
		this.pointerDown = true;
		this.pointerX = pointer.worldX ?? pointer.x;
		this.pointerY = pointer.worldY ?? pointer.y;
	}

	private handlePointerUp(): void {
		this.pointerDown = false;
		if (this.onGrappleRelease) {
			this.onGrappleRelease();
		}
	}

	private handleTouchStart(e: TouchEvent): void {
		e.preventDefault();
		if (e.touches.length > 0) {
			const touch = e.touches[0];
			const canvas = this.scene.game.canvas;
			const rect = canvas.getBoundingClientRect();
			const scaleX = this.scene.scale.width / rect.width;
			const scaleY = this.scene.scale.height / rect.height;

			this.pointerDown = true;
			this.pointerX = (touch.clientX - rect.left) * scaleX;
			this.pointerY = (touch.clientY - rect.top) * scaleY;
		}
	}

	private handleTouchEnd(e: TouchEvent): void {
		e.preventDefault();
		this.pointerDown = false;
		if (this.onGrappleRelease) {
			this.onGrappleRelease();
		}
	}

	getCommands(): KnightCommands {
		const commands: KnightCommands = { ...emptyCommands };

		commands.moveLeft =
			this.cursors?.left?.isDown || this.wasd?.A?.isDown || false;
		commands.moveRight =
			this.cursors?.right?.isDown || this.wasd?.D?.isDown || false;
		commands.crouch =
			this.cursors?.down?.isDown || this.wasd?.S?.isDown || false;

		const spaceDown = this.spaceKey?.isDown || false;
		const upDown = this.cursors?.up?.isDown || false;
		const wDown = this.wasd?.W?.isDown || false;
		const ctrlDown =
			this.ctrlLeftKey?.isDown || this.ctrlRightKey?.isDown || false;

		commands.holdingUp = upDown || wDown;

		commands.attack = spaceDown && !this.prevSpaceDown;
		commands.jump =
			(upDown && !this.prevUpDown) || (wDown && !this.prevWDown);
		commands.roll = ctrlDown && !this.prevCtrlDown;

		this.prevSpaceDown = spaceDown;
		this.prevUpDown = upDown;
		this.prevWDown = wDown;
		this.prevCtrlDown = ctrlDown;

		return commands;
	}

	isPointerDown(): boolean {
		return this.pointerDown;
	}

	getPointerPosition(): { x: number; y: number } {
		return { x: this.pointerX, y: this.pointerY };
	}

	processGameOverInput(): boolean {
		const spaceDown = this.spaceKey?.isDown || false;
		const spaceJustPressed = spaceDown && !this.prevSpaceDown;
		const pointerClicked = this.pointerDown;

		this.prevSpaceDown = spaceDown;

		if (spaceJustPressed || pointerClicked) {
			this.pointerDown = false;
			if (this.onRestartAttempt) {
				this.onRestartAttempt();
			}
			return true;
		}
		return false;
	}

	destroy(): void {
		this.scene.input.off('pointerdown', this.handlePointerDown, this);
		this.scene.input.off('pointerup', this.handlePointerUp, this);

		const canvas = this.scene.game.canvas;
		canvas.removeEventListener('touchstart', this.onTouchStart);
		canvas.removeEventListener('touchend', this.onTouchEnd);

		this.onGrappleRelease = null;
		this.onRestartAttempt = null;
	}
}
