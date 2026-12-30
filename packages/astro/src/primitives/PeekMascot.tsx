import { useId } from 'react';
import type { CSSProperties } from 'react';

export interface PeekMascotProps {
	peeking: boolean;
	size?: number;
	style?: CSSProperties;
}

export function PeekMascot({ peeking, size = 96, style }: PeekMascotProps) {
	const gradient = useId();
	const lift = (dx: number): CSSProperties => ({
		transform: peeking ? `translate(${dx}px, -26px)` : 'translate(0, 0)',
		transition: 'transform 300ms ease-out',
	});
	const eyes = (open: boolean): CSSProperties => ({
		opacity: open !== peeking ? 1 : 0,
		transition: 'opacity 180ms linear',
	});
	return (
		<div
			style={{
				display: 'flex',
				alignItems: 'center',
				justifyContent: 'center',
				...style,
			}}>
			<svg
				width={size}
				height={size}
				viewBox="0 0 140 140"
				aria-hidden="true">
				<defs>
					<linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
						<stop offset="0%" stopColor="#ab98f7" />
						<stop offset="100%" stopColor="#6a35eb" />
					</linearGradient>
				</defs>

				<ellipse cx="70" cy="132" rx="26" ry="5" fill="#000" opacity={0.25} />

				<g>
					<animateTransform
						attributeName="transform"
						type="translate"
						values="0 0; 0 -5; 0 0"
						keyTimes="0; 0.5; 1"
						calcMode="spline"
						keySplines="0.42 0 0.58 1; 0.42 0 0.58 1"
						dur="3.2s"
						repeatCount="indefinite"
					/>
					<path
						d="M28 70 C28 42 47 24 70 24 C93 24 112 42 112 70 L112 104 q-11 12 -22 0 q-11 -12 -22 0 q-11 12 -22 0 q-11 -12 -22 0 Z"
						fill={`url(#${gradient})`}
					/>
					<path
						d="M44 44 C52 33 70 31 78 34 C66 34 54 42 50 56 C47 52 45 48 44 44 Z"
						fill="#fff"
						opacity={0.18}
					/>

					<ellipse cx="48" cy="74" rx="6" ry="4" fill="#fb7185" opacity={0.45} />
					<ellipse cx="92" cy="74" rx="6" ry="4" fill="#fb7185" opacity={0.45} />

					<g style={eyes(true)} data-eyes="open">
						<ellipse cx="57" cy="62" rx="5.5" ry="7.5" fill="#1b1814" />
						<ellipse cx="83" cy="62" rx="5.5" ry="7.5" fill="#1b1814" />
						<circle cx="59" cy="59" r="2" fill="#f5ecd8" />
						<circle cx="85" cy="59" r="2" fill="#f5ecd8" />
					</g>
					<g
						style={eyes(false)}
						data-eyes="closed"
						stroke="#1b1814"
						strokeWidth={3}
						strokeLinecap="round"
						fill="none">
						<path d="M50 63 q7 6 14 0" />
						<path d="M76 63 q7 6 14 0" />
					</g>

					<ellipse cx="70" cy="80" rx="4" ry="5" fill="#1b1814" opacity={0.85} />

					<g style={lift(16)}>
						<circle cx="34" cy="92" r="11" fill="#5827c4" />
						<circle cx="31" cy="89" r="3.5" fill="#ab98f7" opacity={0.6} />
					</g>
					<g style={lift(-16)}>
						<circle cx="106" cy="92" r="11" fill="#5827c4" />
						<circle cx="103" cy="89" r="3.5" fill="#ab98f7" opacity={0.6} />
					</g>
				</g>
			</svg>
		</div>
	);
}
