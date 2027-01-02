import React, {
	useRef,
	useEffect,
	useState,
	useImperativeHandle,
	forwardRef,
	useMemo,
} from 'react';
import Phaser from 'phaser';
import type { LaserGameConfig, GameStatus } from '../core/types';
import { laserEvents } from '../core/events';
import { PhaserContext, type PhaserGameRef } from './use-phaser';

export type { PhaserGameRef };

export interface PhaserGameProps {
	config: LaserGameConfig;
	onReady?: (game: Phaser.Game) => void;
	onDestroy?: () => void;
	className?: string;
	style?: React.CSSProperties;
	children?: React.ReactNode;
}

export const PhaserGame = forwardRef<PhaserGameRef, PhaserGameProps>(
	function PhaserGame(
		{ config, onReady, onDestroy, className, style, children },
		ref,
	) {
		const containerRef = useRef<HTMLDivElement>(null);
		const gameRef = useRef<Phaser.Game | null>(null);
		const pendingDestroyRef = useRef<number | null>(null);
		const [status, setStatus] = useState<GameStatus>('idle');

		useImperativeHandle(
			ref,
			() => ({
				game: gameRef.current,
				status,
			}),
			[status],
		);

		useEffect(() => {
			if (!containerRef.current) return;
			const container = containerRef.current;

			if (pendingDestroyRef.current !== null) {
				window.clearTimeout(pendingDestroyRef.current);
				pendingDestroyRef.current = null;
			}

			if (gameRef.current) {
				const existingCanvas = gameRef.current.canvas;
				if (
					existingCanvas &&
					existingCanvas.parentElement !== container
				) {
					container.appendChild(existingCanvas);
				}
				setStatus(gameRef.current.isBooted ? 'running' : 'booting');
				return scheduleCleanup;
			}

			setStatus('booting');

			const phaserConfig: Phaser.Types.Core.GameConfig = {
				type: Phaser.AUTO,
				width: config.width ?? 800,
				height: config.height ?? 600,
				parent: container,
				scene: config.scenes,
				backgroundColor: config.backgroundColor,
				transparent: config.transparent,
				...(config.physics && { physics: config.physics }),
				...(config.plugins && { plugins: config.plugins }),
				...(config.scale && { scale: config.scale }),
				...(config.input && { input: config.input }),
				...(config.render || config.pixelArt
					? {
							render: config.pixelArt
								? {
										pixelArt: true,
										antialias: false,
										...config.render,
									}
								: config.render,
						}
					: {}),
				...(config.dom && { dom: config.dom }),
				...(config.audio && { audio: config.audio }),
				...(config.callbacks && { callbacks: config.callbacks }),
				...(config.fps && { fps: config.fps }),
			};
			const game = new Phaser.Game(phaserConfig);

			gameRef.current = game;

			game.events.once('ready', () => {
				if (gameRef.current === game) {
					setStatus('running');
					laserEvents.emit('game:ready', { game });
					onReady?.(game);
				}
			});

			return scheduleCleanup;

			function scheduleCleanup() {
				pendingDestroyRef.current = window.setTimeout(() => {
					pendingDestroyRef.current = null;
					const current = gameRef.current;
					if (!current) return;
					setStatus('destroyed');
					laserEvents.emit('game:destroy', undefined as never);
					onDestroy?.();
					current.destroy(true);
					gameRef.current = null;
				}, 0);
			}
		}, [config, onReady, onDestroy]);

		const contextValue = useMemo<PhaserGameRef>(
			() => ({ game: gameRef.current, status }),
			[status],
		);

		return (
			<PhaserContext.Provider value={contextValue}>
				<div ref={containerRef} className={className} style={style} />
				{children}
			</PhaserContext.Provider>
		);
	},
);
