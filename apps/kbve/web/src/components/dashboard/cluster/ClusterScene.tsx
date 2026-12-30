import { useMemo, useRef } from 'react';
import { useFrame, useThree, type ThreeEvent } from '@react-three/fiber';
import { Html } from '@react-three/drei';
import * as THREE from 'three';
import type { Disc } from './clusterLayout';
import { prefersReducedMotion } from '../graphExplorer/hoverFade';

export type Kind = 'node' | 'namespace' | 'peer' | 'workload';

export interface Mark extends Disc {
	kind: Kind;
	label: string;
	/** Fill colour. */
	color: string;
	/** Rim colour, the mark's health. */
	rim: string;
	/** 0..1 arc drawn around the rim, e.g. memory used of capacity. */
	arc?: number;
	/** Seconds per pulse along its link to the centre; none when idle. */
	pulse?: number;
	dim?: boolean;
	showLabel?: boolean;
	sub?: string;
	/** Colour of the Argo CD sync tick at the top of the rim; none when no app deploys here. */
	tick?: string;
	/** Colour of the corner badge an OutOfSync or Degraded app raises. */
	badge?: string;
	/** An app here is stalled: the rim pulses. */
	stalled?: boolean;
	/** Colour of the flare a firing alert raises. */
	flare?: string;
	/** Share of log lines at error level, drawn red inside the rim. */
	errors?: { share: number; color: string };
}

export interface View {
	x: number;
	y: number;
	/** Half the width and height to keep in frame. */
	w: number;
	h: number;
}

interface Props {
	marks: Mark[];
	links: {
		from: Disc;
		to: Disc;
		color: string;
		pulse?: number;
		dim?: boolean;
	}[];
	guides: { x: number; y: number }[];
	view: View;
	selected: string | null;
	hovered: string | null;
	onHover: (m: Mark | null) => void;
	onPick: (m: Mark) => void;
}

const DISC = new THREE.CircleGeometry(1, 48);
const RIM = new THREE.RingGeometry(1, 1.08, 64);
const DOT = new THREE.CircleGeometry(1, 12);
const BADGE = new THREE.CircleGeometry(1, 24);
const TICK = new THREE.PlaneGeometry(1, 1);
const FLARE = new THREE.RingGeometry(1, 1.1, 64);
const FLARE_S = 1.6;

/** A ring that swells out of the mark and fades, once per `FLARE_S`; still under reduced motion. */
function Flare({ color, alpha }: { color: string; alpha: number }) {
	const ring = useRef<THREE.Mesh>(null);
	const t = useRef(Math.random());
	const still = prefersReducedMotion();
	useFrame((_, dt) => {
		const m = ring.current;
		if (!m) return;
		const mat = m.material as THREE.MeshBasicMaterial;
		if (still) {
			m.scale.setScalar(1.35);
			mat.opacity = 0.7 * alpha;
			return;
		}
		t.current = (t.current + Math.min(dt, 0.1) / FLARE_S) % 1;
		m.scale.setScalar(1.12 + t.current * 0.8);
		mat.opacity = (1 - t.current) * 0.85 * alpha;
	});
	return (
		<mesh ref={ring} geometry={FLARE}>
			<meshBasicMaterial color={color} transparent opacity={0} />
		</mesh>
	);
}

/** The rim breathing, for an app stuck mid-sync or mid-rollout. */
function Stall({ color, alpha }: { color: string; alpha: number }) {
	const ring = useRef<THREE.Mesh>(null);
	const t = useRef(0);
	const still = prefersReducedMotion();
	useFrame((_, dt) => {
		const m = ring.current;
		if (!m) return;
		t.current += Math.min(dt, 0.1);
		const k = still ? 0.5 : 0.5 + 0.5 * Math.sin(t.current * Math.PI);
		m.scale.setScalar(1.04 + k * 0.08);
		(m.material as THREE.MeshBasicMaterial).opacity = (0.25 + k * 0.6) * alpha;
	});
	return (
		<mesh ref={ring} geometry={RIM}>
			<meshBasicMaterial color={color} transparent opacity={0} />
		</mesh>
	);
}

function Fit({ view }: { view: View }) {
	const { camera, size } = useThree();
	const still = prefersReducedMotion();
	useFrame((_, dt) => {
		const cam = camera as THREE.OrthographicCamera;
		const zoom = Math.min(size.width / view.w, size.height / view.h) / 2;
		const k = still ? 1 : 1 - Math.exp(-Math.min(dt, 0.1) * 6);
		cam.position.x += (view.x - cam.position.x) * k;
		cam.position.y += (view.y - cam.position.y) * k;
		cam.zoom += (zoom - cam.zoom) * k;
		cam.updateProjectionMatrix();
	});
	return null;
}

function Guide({ rx, ry }: { rx: number; ry: number }) {
	const geo = useMemo(() => {
		const pts = Array.from({ length: 128 }, (_, i) => {
			const a = (i / 128) * Math.PI * 2;
			return new THREE.Vector3(Math.cos(a) * rx, Math.sin(a) * ry, -2);
		});
		return new THREE.BufferGeometry().setFromPoints(pts);
	}, [rx, ry]);
	return (
		<lineLoop>
			<primitive object={geo} attach="geometry" />
			<lineBasicMaterial color="#888" transparent opacity={0.12} />
		</lineLoop>
	);
}

function Link({
	from,
	to,
	color,
	pulse,
	dim,
}: {
	from: Disc;
	to: Disc;
	color: string;
	pulse?: number;
	dim?: boolean;
}) {
	const geo = useMemo(
		() =>
			new THREE.BufferGeometry().setFromPoints([
				new THREE.Vector3(from.x, from.y, -1),
				new THREE.Vector3(to.x, to.y, -1),
			]),
		[from.x, from.y, to.x, to.y],
	);
	const dot = useRef<THREE.Mesh>(null);
	const phase = useRef(Math.random());
	const still = prefersReducedMotion();
	useFrame((_, dt) => {
		const m = dot.current;
		if (!m) return;
		if (!pulse || still) {
			m.visible = false;
			return;
		}
		m.visible = true;
		phase.current = (phase.current + Math.min(dt, 0.1) / pulse) % 1;
		const t = phase.current;
		m.position.set(
			from.x + (to.x - from.x) * t,
			from.y + (to.y - from.y) * t,
			-0.5,
		);
		(m.material as THREE.MeshBasicMaterial).opacity =
			(dim ? 0.15 : 0.9) * Math.sin(Math.PI * t);
	});
	return (
		<group>
			<lineSegments>
				<primitive object={geo} attach="geometry" />
				<lineBasicMaterial
					color={color}
					transparent
					opacity={dim ? 0.05 : 0.22}
				/>
			</lineSegments>
			<mesh ref={dot} geometry={DOT} scale={3}>
				<meshBasicMaterial color={color} transparent opacity={0} />
			</mesh>
		</group>
	);
}

function MarkView({
	m,
	selected,
	hovered,
	onHover,
	onPick,
}: {
	m: Mark;
	selected: boolean;
	hovered: boolean;
	onHover: Props['onHover'];
	onPick: Props['onPick'];
}) {
	const arc = useMemo(
		() =>
			m.arc != null && m.arc > 0
				? new THREE.RingGeometry(
						1.14,
						1.26,
						64,
						1,
						Math.PI / 2,
						-Math.min(1, m.arc) * Math.PI * 2,
					)
				: null,
		[m.arc],
	);
	const share = m.errors?.share ?? 0;
	const errArc = useMemo(
		() =>
			share > 0
				? new THREE.RingGeometry(
						0.84,
						0.98,
						64,
						1,
						Math.PI / 2,
						-Math.max(0.02, Math.min(1, share)) * Math.PI * 2,
					)
				: null,
		[share],
	);
	const z = m.kind === 'workload' ? 2 : m.kind === 'node' ? 1 : 0;
	const lit = selected || hovered;
	const alpha = m.dim ? 0.18 : 1;
	return (
		<group position={[m.x, m.y, z]}>
			<mesh
				geometry={DISC}
				scale={m.r}
				onPointerOver={(e: ThreeEvent<PointerEvent>) => {
					e.stopPropagation();
					onHover(m);
				}}
				onPointerOut={() => onHover(null)}
				onClick={(e: ThreeEvent<MouseEvent>) => {
					e.stopPropagation();
					onPick(m);
				}}>
				<meshBasicMaterial
					color={m.color}
					transparent
					opacity={(lit ? 0.5 : 0.28) * alpha}
				/>
			</mesh>
			<mesh geometry={RIM} scale={m.r}>
				<meshBasicMaterial
					color={m.rim}
					transparent
					opacity={(lit ? 1 : 0.75) * alpha}
				/>
			</mesh>
			{arc && (
				<mesh geometry={arc} scale={m.r}>
					<meshBasicMaterial
						color={m.color}
						transparent
						opacity={0.95 * alpha}
					/>
				</mesh>
			)}
			{errArc && m.errors && (
				<mesh geometry={errArc} scale={m.r}>
					<meshBasicMaterial
						color={m.errors.color}
						transparent
						opacity={0.85 * alpha}
					/>
				</mesh>
			)}
			{m.stalled && (
				<group scale={m.r}>
					<Stall color={m.rim} alpha={alpha} />
				</group>
			)}
			{m.flare && (
				<group scale={m.r}>
					<Flare color={m.flare} alpha={alpha} />
				</group>
			)}
			{m.tick && (
				<mesh
					geometry={TICK}
					position={[0, m.r * 1.08 + 3.5, 0.5]}
					scale={[2.4, 7, 1]}>
					<meshBasicMaterial color={m.tick} transparent opacity={alpha} />
				</mesh>
			)}
			{m.badge && (
				<group position={[m.r * 0.74, m.r * 0.74, 1]}>
					<mesh geometry={BADGE} scale={Math.max(4.5, m.r * 0.24) + 1.2}>
						<meshBasicMaterial color="#000" transparent opacity={0.6 * alpha} />
					</mesh>
					<mesh geometry={BADGE} scale={Math.max(4.5, m.r * 0.24)}>
						<meshBasicMaterial color={m.badge} transparent opacity={alpha} />
					</mesh>
				</group>
			)}
			{selected && (
				<mesh geometry={RIM} scale={m.r * 1.4}>
					<meshBasicMaterial color={m.rim} transparent opacity={0.5} />
				</mesh>
			)}
			{(m.showLabel || lit) && !m.dim && (
				<Html
					center
					position={[0, m.kind === 'node' ? 0 : -m.r - 10, 3]}
					zIndexRange={[20, 0]}
					pointerEvents="none">
					<span
						className={`cmap-label cmap-label--${m.kind}${lit ? ' is-lit' : ''}`}>
						{m.label}
						{m.sub && <small>{m.sub}</small>}
					</span>
				</Html>
			)}
		</group>
	);
}

export default function ClusterScene({
	marks,
	links,
	guides,
	view,
	selected,
	hovered,
	onHover,
	onPick,
}: Props) {
	return (
		<>
			<Fit view={view} />
			{guides.map((g) => (
				<Guide key={`${g.x}:${g.y}`} rx={g.x} ry={g.y} />
			))}
			{links.map((l, i) => (
				<Link key={`${l.to.id}-${i}`} {...l} />
			))}
			{marks.map((m) => (
				<MarkView
					key={`${m.kind}:${m.id}`}
					m={m}
					selected={selected === `${m.kind}:${m.id}`}
					hovered={hovered === `${m.kind}:${m.id}`}
					onHover={onHover}
					onPick={onPick}
				/>
			))}
		</>
	);
}
