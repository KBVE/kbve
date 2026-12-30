import {
	useCallback,
	useEffect,
	useLayoutEffect,
	useMemo,
	useRef,
	useState,
} from 'react';
import { useThree, useFrame, type ThreeEvent } from '@react-three/fiber';
import { MapControls } from '@react-three/drei';
import type { MapControls as MapControlsImpl } from 'three-stdlib';
import * as THREE from 'three';
import {
	communityColor,
	tierColor,
	type DirChunk,
	type Overview,
} from './useMonorepoGraph';
import {
	buildEdgeGeo,
	buildAdjacency,
	sourceUrl,
	topInstanceFirst,
} from './graphGeo';
import GraphLabels, { type LabelItem } from './GraphLabels';
import { HoverFade, prefersReducedMotion } from './hoverFade';

const CIRCLE = new THREE.CircleGeometry(1, 24);
const DOT = new THREE.CircleGeometry(1, 8);
const GLOW_PLANE = new THREE.PlaneGeometry(2, 2);
const GLOW_SCALE = 1.9;

let glowTexture: THREE.Texture | null = null;
function glowMap(): THREE.Texture {
	if (glowTexture) return glowTexture;
	const c = document.createElement('canvas');
	c.width = c.height = 128;
	const g = c.getContext('2d');
	if (g) {
		const grad = g.createRadialGradient(64, 64, 0, 64, 64, 64);
		grad.addColorStop(0, 'rgba(255,255,255,0.55)');
		grad.addColorStop(0.45, 'rgba(255,255,255,0.18)');
		grad.addColorStop(1, 'rgba(255,255,255,0)');
		g.fillStyle = grad;
		g.fillRect(0, 0, 128, 128);
	}
	glowTexture = new THREE.CanvasTexture(c);
	return glowTexture;
}

// three's raycaster ignores `visible`, so a faded-out tier would still take
// hovers and clicks meant for the one drawn over it.
const NO_RAYCAST = () => {};
function setPickable(mesh: THREE.InstancedMesh | null, on: boolean) {
	if (!mesh) return;
	mesh.raycast = on ? THREE.InstancedMesh.prototype.raycast : NO_RAYCAST;
}

function paintInstances(
	mesh: THREE.InstancedMesh | null,
	base: Float32Array,
	factors: Float32Array,
) {
	if (!mesh) return;
	const attr = (mesh.instanceColor ??= new THREE.InstancedBufferAttribute(
		new Float32Array(base.length),
		3,
	));
	const out = attr.array as Float32Array;
	for (let i = 0; i < factors.length; i++) {
		const f = factors[i];
		out[i * 3] = base[i * 3] * f;
		out[i * 3 + 1] = base[i * 3 + 1] * f;
		out[i * 3 + 2] = base[i * 3 + 2] * f;
	}
	attr.needsUpdate = true;
}

// Enhanced node sizing for better mobile visibility
const MIN_DIR_RADIUS = 8; // Minimum directory node size
const MIN_FILE_RADIUS = 10; // Minimum file node size (slightly larger for touch targets)

const FILE_IN = 3.5;
const SYMBOL_IN = 14;
const FLY_SECONDS = 0.6;
const PREVIEW_MS = 2000;

export type ColorMode = 'dir' | 'community';

export interface HoverInfo {
	kind: 'dir' | 'file' | 'symbol';
	label: string;
	sub: string;
	x: number;
	y: number;
}

interface DirNodeLike {
	id: string;
	label: string;
	n: number;
	files: number;
	ref?: string;
	moon?: { projects: { name: string; type?: string }[] };
}

interface Props {
	overview: Overview;
	loadDir: (slug: string) => Promise<DirChunk | null>;
	getChunk: (slug: string) => DirChunk | null;
	colorMode: ColorMode;
	labelHost: HTMLDivElement | null;
	focusRequest: { id: string; seq: number } | null;
	zoomTrigger: { delta: number; seq: number } | null;
	resetTrigger: number;
	onHover: (h: HoverInfo | null) => void;
	onPickDir: (dir: DirNodeLike | null) => void;
	zoomReadout?: React.RefObject<HTMLElement | null>;
}

function easeOutCubic(t: number): number {
	return 1 - Math.pow(1 - t, 3);
}

export default function TieredGraphScene({
	overview,
	loadDir,
	getChunk,
	colorMode,
	labelHost,
	focusRequest,
	zoomTrigger,
	resetTrigger,
	onHover,
	onPickDir,
	zoomReadout,
}: Props) {
	const { camera, size, setEvents } = useThree();
	const controls = useRef<MapControlsImpl>(null);
	const fitZoom = useRef(1);
	const dirMesh = useRef<THREE.InstancedMesh>(null);
	const dirOutline = useRef<THREE.InstancedMesh>(null);
	const dirMat = useRef<THREE.MeshBasicMaterial>(null);
	const dirGlow = useRef<THREE.InstancedMesh>(null);
	const glowMat = useRef<THREE.MeshBasicMaterial>(null);
	const outlineMat = useRef<THREE.MeshBasicMaterial>(null);
	const dirEdgeMat = useRef<THREE.LineBasicMaterial>(null);
	const dirHiEdgeMat = useRef<THREE.LineBasicMaterial>(null);
	const shownZoom = useRef('');
	const [activeSlug, setActiveSlug] = useState<string | null>(null);
	const [, setChunkVersion] = useState(0);
	const [hiDir, setHiDir] = useState<number | null>(null);
	const dirLabelOp = useRef(0.9);
	const lastTap = useRef<{ time: number; x: number; y: number } | null>(null);

	const adjacency = useMemo(
		() => buildAdjacency(overview.dirEdges),
		[overview],
	);
	const dirFade = useMemo(
		() => new HoverFade(overview.dirs.length, adjacency, 1.25, 0.18),
		[overview, adjacency],
	);

	// A preview's auto-hide belongs to that preview: any later tooltip write
	// cancels it, or it would blank the tooltip of whatever is hovered by then.
	const previewTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
	const hover = useCallback(
		(h: HoverInfo | null) => {
			if (previewTimer.current != null) clearTimeout(previewTimer.current);
			previewTimer.current = null;
			onHover(h);
		},
		[onHover],
	);
	const preview = useCallback(
		(h: HoverInfo) => {
			hover(h);
			previewTimer.current = setTimeout(() => hover(null), PREVIEW_MS);
		},
		[hover],
	);
	useEffect(
		() => () => {
			if (previewTimer.current != null) clearTimeout(previewTimer.current);
		},
		[],
	);

	const fly = useRef<null | {
		sx: number;
		sy: number;
		ex: number;
		ey: number;
		sz: number;
		ez: number;
		t: number;
	}>(null);

	const startFly = (ex: number, ey: number, ez: number) => {
		const cam = camera as THREE.OrthographicCamera;
		fly.current = {
			sx: cam.position.x,
			sy: cam.position.y,
			ex,
			ey,
			sz: cam.zoom,
			ez,
			t: 0,
		};
	};

	useEffect(() => {
		setEvents({ filter: topInstanceFirst });
	}, [setEvents]);

	// Fit camera to directory bounds; share centre with the controls target.
	useEffect(() => {
		const xs = overview.dirs.map((d) => d.x);
		const ys = overview.dirs.map((d) => d.y);
		const cx = (Math.min(...xs) + Math.max(...xs)) / 2;
		const cy = (Math.min(...ys) + Math.max(...ys)) / 2;
		const spanX = Math.max(Math.max(...xs) - Math.min(...xs), 1);
		const spanY = Math.max(Math.max(...ys) - Math.min(...ys), 1);
		const zoom = Math.min(
			size.width / (spanX * 1.25),
			size.height / (spanY * 1.25),
		);
		camera.position.set(cx, cy, 100);
		(camera as THREE.OrthographicCamera).zoom = zoom;
		camera.updateProjectionMatrix();
		fitZoom.current = zoom;
		if (controls.current) {
			controls.current.target.set(cx, cy, 0);
			controls.current.update();
		}
	}, [overview, camera, size.width, size.height]);

	// Track user interaction state to prevent automatic behaviors during manual pan/zoom
	const isUserInteracting = useRef(false);

	// Cancel an in-flight fly when the user grabs the controls.
	useEffect(() => {
		const c = controls.current;
		if (!c) return;
		const onStart = () => {
			fly.current = null;
			isUserInteracting.current = true;
			hover(null);
		};
		const onEnd = () => {
			isUserInteracting.current = false;
		};
		c.addEventListener('start', onStart);
		c.addEventListener('end', onEnd);
		return () => {
			c.removeEventListener('start', onStart);
			c.removeEventListener('end', onEnd);
		};
	}, []);

	// External focus request (search box): fly to the directory + activate it.
	useEffect(() => {
		if (!focusRequest) return;
		const idx = overview.dirs.findIndex((d) => d.id === focusRequest.id);
		if (idx < 0) return;
		const d = overview.dirs[idx];
		startFly(d.x, d.y, fitZoom.current * 6);
		setActiveSlug(d.id);
		loadDir(d.id).then((c) => c && setChunkVersion((v) => v + 1));
		onPickDir({
			id: d.id,
			label: d.label,
			n: d.n,
			files: d.files,
			ref: d.ref,
			moon: d.moon,
		});
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [focusRequest]);

	// Handle zoom button triggers
	useEffect(() => {
		if (!zoomTrigger || !controls.current) return;
		const cam = camera as THREE.OrthographicCamera;
		const newZoom = cam.zoom * zoomTrigger.delta;
		const clampedZoom = Math.max(
			fitZoom.current * 0.5,
			Math.min(fitZoom.current * 60, newZoom),
		);
		cam.zoom = clampedZoom;
		cam.updateProjectionMatrix();
		controls.current.update();
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [zoomTrigger]);

	// Handle reset view trigger
	useEffect(() => {
		if (resetTrigger === 0) return;
		const xs = overview.dirs.map((d) => d.x);
		const ys = overview.dirs.map((d) => d.y);
		const cx = (Math.min(...xs) + Math.max(...xs)) / 2;
		const cy = (Math.min(...ys) + Math.max(...ys)) / 2;
		startFly(cx, cy, fitZoom.current);
		setActiveSlug(null);
		onPickDir(null);
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [resetTrigger]);

	useLayoutEffect(() => {
		const mesh = dirOutline.current;
		if (!mesh) return;
		const m = new THREE.Matrix4();
		const col = new THREE.Color('#0b0c0b');
		overview.dirs.forEach((d, i) => {
			const r = Math.max(d.r, MIN_DIR_RADIUS) * 1.05;
			m.compose(
				new THREE.Vector3(d.x, d.y, -0.5),
				new THREE.Quaternion(),
				new THREE.Vector3(r, r, 1),
			);
			mesh.setMatrixAt(i, m);
			mesh.setColorAt(i, col);
		});
		mesh.instanceMatrix.needsUpdate = true;
		if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
	}, [overview]);

	useLayoutEffect(() => {
		const mesh = dirGlow.current;
		if (!mesh) return;
		const m = new THREE.Matrix4();
		const col = new THREE.Color();
		overview.dirs.forEach((d, i) => {
			const r = Math.max(d.r, MIN_DIR_RADIUS) * GLOW_SCALE;
			m.compose(
				new THREE.Vector3(d.x, d.y, -1),
				new THREE.Quaternion(),
				new THREE.Vector3(r, r, 1),
			);
			mesh.setMatrixAt(i, m);
			const [r0, g0, b0] =
				colorMode === 'community' ? communityColor(d.c) : tierColor(d.label);
			mesh.setColorAt(i, col.setRGB(r0, g0, b0));
		});
		mesh.instanceMatrix.needsUpdate = true;
		if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
	}, [overview, colorMode]);

	useLayoutEffect(() => {
		const mesh = dirMesh.current;
		if (!mesh) return;
		const m = new THREE.Matrix4();
		overview.dirs.forEach((d, i) => {
			// Ensure minimum node size for better mobile touch targets
			const nodeRadius = Math.max(d.r, MIN_DIR_RADIUS);
			m.compose(
				new THREE.Vector3(d.x, d.y, 0),
				new THREE.Quaternion(),
				new THREE.Vector3(nodeRadius, nodeRadius, 1),
			);
			mesh.setMatrixAt(i, m);
		});
		mesh.instanceMatrix.needsUpdate = true;
	}, [overview]);

	const dirBase = useMemo(() => {
		const base = new Float32Array(overview.dirs.length * 3);
		overview.dirs.forEach((d, i) => {
			base.set(
				colorMode === 'community' ? communityColor(d.c) : tierColor(d.label),
				i * 3,
			);
		});
		return base;
	}, [overview, colorMode]);

	useLayoutEffect(() => {
		paintInstances(dirMesh.current, dirBase, dirFade.factors);
	}, [dirBase, dirFade]);

	const dirNodes = overview.dirs;
	const dirEdgeGeo = useMemo(() => {
		const geo = buildEdgeGeo(dirNodes, overview.dirEdges, -2, {
			minBright: 0.3,
		});
		return geo;
	}, [overview, dirNodes]);

	// Dispose edge geometries on cleanup
	useEffect(() => {
		return () => {
			dirEdgeGeo.dispose();
		};
	}, [dirEdgeGeo]);
	const dirHiEdgeGeo = useMemo(() => {
		if (hiDir == null) return null;
		return buildEdgeGeo(dirNodes, overview.dirEdges, -1.5, {
			keep: (e) => e[0] === hiDir || e[1] === hiDir,
			minBright: 0.7,
		});
	}, [overview, dirNodes, hiDir]);

	// Dispose highlight edge geometry when it changes
	useEffect(() => {
		return () => {
			dirHiEdgeGeo?.dispose();
		};
	}, [dirHiEdgeGeo]);

	const dirLabels = useMemo<LabelItem[]>(
		() =>
			overview.dirs.map((d) => ({
				id: d.id,
				x: d.x,
				y: d.y,
				text: d.label,
				tier: 'dir',
				priority: Math.log(d.n + 1),
			})),
		[overview],
	);

	useFrame((_, dt) => {
		const cam = camera as THREE.OrthographicCamera;
		if (fly.current && controls.current) {
			const f = fly.current;
			f.t = Math.min(1, f.t + Math.min(dt, 0.1) / FLY_SECONDS);
			const e = easeOutCubic(f.t);
			const x = f.sx + (f.ex - f.sx) * e;
			const y = f.sy + (f.ey - f.sy) * e;
			cam.position.set(x, y, 100);
			cam.zoom = f.sz + (f.ez - f.sz) * e;
			cam.updateProjectionMatrix();
			controls.current.target.set(x, y, 0);
			controls.current.update();
			if (f.t >= 1) fly.current = null;
		}

		const rel = cam.zoom / fitZoom.current;
		const dop = THREE.MathUtils.clamp(
			1 - (rel - FILE_IN) / (SYMBOL_IN * 0.6 - FILE_IN),
			0.05,
			0.9,
		);
		if (dirMat.current) dirMat.current.opacity = dop;
		if (outlineMat.current) outlineMat.current.opacity = dop;
		if (dirFade.step(dt, prefersReducedMotion()))
			paintInstances(dirMesh.current, dirBase, dirFade.factors);
		if (glowMat.current)
			glowMat.current.opacity =
				dop * THREE.MathUtils.lerp(0.9, 0.3, dirFade.focus);
		if (dirEdgeMat.current)
			dirEdgeMat.current.opacity = THREE.MathUtils.lerp(
				0.42,
				0.12,
				dirFade.focus,
			);
		if (dirHiEdgeMat.current) dirHiEdgeMat.current.opacity = dirFade.edges;
		dirLabelOp.current = dop;
		setPickable(dirMesh.current, dop > 0.1);

		const zoomText = `${rel.toFixed(1)}×`;
		if (zoomReadout?.current && shownZoom.current !== zoomText) {
			zoomReadout.current.textContent = zoomText;
			shownZoom.current = zoomText;
		}

		// Only auto-load directories when user is NOT actively panning/zooming
		if (!isUserInteracting.current) {
			if (rel >= FILE_IN) {
				const tx = controls.current?.target.x ?? cam.position.x;
				const ty = controls.current?.target.y ?? cam.position.y;
				let best: string | null = null;
				let bestD = Infinity;
				for (const d of overview.dirs) {
					const dd = (d.x - tx) ** 2 + (d.y - ty) ** 2;
					if (dd < bestD) {
						bestD = dd;
						best = d.id;
					}
				}
				if (best && best !== activeSlug) {
					setActiveSlug(best);
					loadDir(best).then((c) => c && setChunkVersion((v) => v + 1));
				}
			} else if (activeSlug !== null) {
				setActiveSlug(null);
			}
		}
	});

	const activeChunk = activeSlug ? getChunk(activeSlug) : null;

	return (
		<>
			<MapControls
				ref={controls}
				enableRotate={false}
				screenSpacePanning
				minZoom={fitZoom.current * 0.5}
				maxZoom={fitZoom.current * 60}
			/>

			<lineSegments geometry={dirEdgeGeo}>
				<lineBasicMaterial
					ref={dirEdgeMat}
					vertexColors
					transparent
					opacity={0.42}
					blending={THREE.AdditiveBlending}
					depthWrite={false}
				/>
			</lineSegments>
			{dirHiEdgeGeo && (
				<lineSegments geometry={dirHiEdgeGeo}>
					<lineBasicMaterial
						ref={dirHiEdgeMat}
						vertexColors
						transparent
						opacity={0}
						blending={THREE.AdditiveBlending}
						depthWrite={false}
					/>
				</lineSegments>
			)}

			<instancedMesh
				ref={dirGlow}
				args={[GLOW_PLANE, undefined, overview.dirs.length]}
				raycast={NO_RAYCAST}>
				<meshBasicMaterial
					ref={glowMat}
					map={glowMap()}
					transparent
					opacity={0.8}
					blending={THREE.AdditiveBlending}
					depthWrite={false}
				/>
			</instancedMesh>

			<instancedMesh
				ref={dirOutline}
				args={[CIRCLE, undefined, overview.dirs.length]}
				raycast={NO_RAYCAST}>
				<meshBasicMaterial ref={outlineMat} transparent opacity={0.9} />
			</instancedMesh>

			<instancedMesh
				ref={dirMesh}
				args={[CIRCLE, undefined, overview.dirs.length]}
				onPointerMove={(e: ThreeEvent<PointerEvent>) => {
					const i = e.instanceId;
					if (i == null) return;
					e.stopPropagation();
					if (dirFade.hover(i)) setHiDir(i);
					const d = overview.dirs[i];

					// Only show tooltip on non-touch devices
					if (e.pointerType !== 'touch') {
						hover({
							kind: 'dir',
							label: d.label,
							sub: `${d.n.toLocaleString()} symbols · ${d.files} files`,
							x: e.nativeEvent.clientX,
							y: e.nativeEvent.clientY,
						});
					}
				}}
				onPointerOut={() => {
					dirFade.hover(null);
					hover(null);
				}}
				onClick={(e: ThreeEvent<MouseEvent>) => {
					const i = e.instanceId;
					if (i == null) return;
					e.stopPropagation();
					const d = overview.dirs[i];

					// Handle double-tap to zoom on mobile
					const now = Date.now();
					const tap = lastTap.current;
					if (
						tap &&
						now - tap.time < 300 &&
						Math.abs(e.nativeEvent.clientX - tap.x) < 30 &&
						Math.abs(e.nativeEvent.clientY - tap.y) < 30
					) {
						// Double tap - zoom in more aggressively
						startFly(d.x, d.y, fitZoom.current * 12);
						lastTap.current = null;
					} else {
						// Single tap - pick and focus
						onPickDir({
							id: d.id,
							label: d.label,
							n: d.n,
							files: d.files,
							ref: d.ref,
							moon: d.moon,
						});
						loadDir(d.id);
						startFly(d.x, d.y, fitZoom.current * 6);
						lastTap.current = {
							time: now,
							x: e.nativeEvent.clientX,
							y: e.nativeEvent.clientY,
						};
					}
				}}>
				<meshBasicMaterial ref={dirMat} transparent opacity={0.9} />
			</instancedMesh>

			{activeChunk && (
				<DirDetail
					key={activeSlug!}
					chunk={activeChunk}
					fitZoom={fitZoom.current}
					colorMode={colorMode}
					labelHost={labelHost}
					onHover={hover}
					onPreview={preview}
				/>
			)}

			<GraphLabels
				host={labelHost}
				items={dirLabels}
				maxVisible={40}
				opacityRef={dirLabelOp}
			/>
		</>
	);
}

interface DetailProps {
	chunk: DirChunk;
	fitZoom: number;
	colorMode: ColorMode;
	labelHost: HTMLDivElement | null;
	onHover: (h: HoverInfo | null) => void;
	onPreview: (h: HoverInfo) => void;
}

function DirDetail({
	chunk,
	fitZoom,
	colorMode,
	labelHost,
	onHover,
	onPreview,
}: DetailProps) {
	const { camera } = useThree();
	const fileMesh = useRef<THREE.InstancedMesh>(null);
	const symMesh = useRef<THREE.InstancedMesh>(null);
	const fileGroup = useRef<THREE.Group>(null);
	const symGroup = useRef<THREE.Group>(null);
	const fileMat = useRef<THREE.MeshBasicMaterial>(null);
	const symMat = useRef<THREE.MeshBasicMaterial>(null);
	const fileLabelOp = useRef(0);
	const fileHiEdgeMat = useRef<THREE.LineBasicMaterial>(null);
	const [hiFile, setHiFile] = useState<number | null>(null);
	const lastFileTap = useRef<{ time: number; index: number } | null>(null);

	const fileAdj = useMemo(() => buildAdjacency(chunk.fileEdges), [chunk]);
	const fileFade = useMemo(
		() => new HoverFade(chunk.files.length, fileAdj, 1.15, 0.2),
		[chunk, fileAdj],
	);

	useLayoutEffect(() => {
		const mesh = fileMesh.current;
		if (!mesh) return;
		const m = new THREE.Matrix4();
		chunk.files.forEach((f, i) => {
			// Improved file node sizing with better minimum for mobile
			const rad = Math.max(MIN_FILE_RADIUS, 7 + Math.sqrt(f.n) * 2.6);
			m.compose(
				new THREE.Vector3(f.x, f.y, 1),
				new THREE.Quaternion(),
				new THREE.Vector3(rad, rad, 1),
			);
			mesh.setMatrixAt(i, m);
		});
		mesh.instanceMatrix.needsUpdate = true;
	}, [chunk]);

	const fileBase = useMemo(() => {
		const [r, g, b] = tierColor(chunk.dir);
		const base = new Float32Array(chunk.files.length * 3);
		for (let i = 0; i < chunk.files.length; i++) {
			base.set([r * 0.62, g * 0.62, b * 0.62], i * 3);
		}
		return base;
	}, [chunk]);

	useLayoutEffect(() => {
		paintInstances(fileMesh.current, fileBase, fileFade.factors);
	}, [fileBase, fileFade]);

	useLayoutEffect(() => {
		const mesh = symMesh.current;
		if (!mesh) return;
		const m = new THREE.Matrix4();
		const col = new THREE.Color();
		chunk.symbols.forEach((s, i) => {
			// Slightly larger symbols for better mobile visibility
			const symbolSize = 5;
			m.compose(
				new THREE.Vector3(s.x, s.y, 2),
				new THREE.Quaternion(),
				new THREE.Vector3(symbolSize, symbolSize, 1),
			);
			mesh.setMatrixAt(i, m);
			const [r, g, b] =
				colorMode === 'community' ? communityColor(s.c) : tierColor(chunk.dir);
			// Slightly brighter symbols for better distinction
			mesh.setColorAt(i, col.setRGB(r * 1.1, g * 1.1, b * 1.1));
		});
		mesh.instanceMatrix.needsUpdate = true;
		if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
	}, [chunk, colorMode]);

	const fileEdgeGeo = useMemo(
		() =>
			buildEdgeGeo(chunk.files, chunk.fileEdges, 0.5, {
				minBright: 0.35,
			}),
		[chunk],
	);
	const fileHiEdgeGeo = useMemo(() => {
		if (hiFile == null) return null;
		return buildEdgeGeo(chunk.files, chunk.fileEdges, 0.7, {
			keep: (e) => e[0] === hiFile || e[1] === hiFile,
			minBright: 0.8,
		});
	}, [chunk, hiFile]);
	const symEdgeGeo = useMemo(
		() =>
			buildEdgeGeo(chunk.symbols, chunk.symbolEdges, 1.5, {
				minBright: 0.25,
			}),
		[chunk],
	);

	const fileLabels = useMemo<LabelItem[]>(
		() =>
			chunk.files.map((f) => ({
				id: `${chunk.dir}/${f.i}`,
				x: f.x,
				y: f.y,
				text: f.label,
				tier: 'file',
				priority: Math.log(f.n + 1),
			})),
		[chunk],
	);

	useFrame((_, dt) => {
		if (fileFade.step(dt, prefersReducedMotion()))
			paintInstances(fileMesh.current, fileBase, fileFade.factors);
		if (fileHiEdgeMat.current) fileHiEdgeMat.current.opacity = fileFade.edges;

		const rel = (camera as THREE.OrthographicCamera).zoom / fitZoom;
		const fileT = THREE.MathUtils.clamp(
			(rel - FILE_IN) / (SYMBOL_IN - FILE_IN),
			0,
			1,
		);
		const symT = THREE.MathUtils.clamp(
			(rel - SYMBOL_IN) / (SYMBOL_IN * 1.5 - SYMBOL_IN),
			0,
			1,
		);
		if (fileGroup.current) fileGroup.current.visible = fileT > 0.02;
		if (fileMat.current) fileMat.current.opacity = fileT * (1 - symT * 0.55);
		if (symGroup.current) symGroup.current.visible = symT > 0.02;
		if (symMat.current) symMat.current.opacity = symT;
		setPickable(fileMesh.current, fileT > 0.1 && symT < 0.9);
		setPickable(symMesh.current, symT > 0.1);
		fileLabelOp.current = Math.min(1, fileT * 2.5) * (1 - symT * 0.7);
	});

	return (
		<>
			<group ref={fileGroup}>
				<lineSegments geometry={fileEdgeGeo}>
					<lineBasicMaterial
						vertexColors
						transparent
						opacity={0.28}
						blending={THREE.AdditiveBlending}
						depthWrite={false}
					/>
				</lineSegments>
				{fileHiEdgeGeo && (
					<lineSegments geometry={fileHiEdgeGeo}>
						<lineBasicMaterial
							ref={fileHiEdgeMat}
							vertexColors
							transparent
							opacity={0}
						/>
					</lineSegments>
				)}
				<instancedMesh
					ref={fileMesh}
					args={[CIRCLE, undefined, chunk.files.length]}
					onPointerMove={(e: ThreeEvent<PointerEvent>) => {
						const i = e.instanceId;
						if (i == null) return;
						e.stopPropagation();
						if (fileFade.hover(i)) setHiFile(i);
						const f = chunk.files[i];

						// Only show tooltip on non-touch devices
						if (e.pointerType !== 'touch') {
							onHover({
								kind: 'file',
								label: f.label,
								sub: `${f.path} · ${f.n} symbols`,
								x: e.nativeEvent.clientX,
								y: e.nativeEvent.clientY,
							});
						}
					}}
					onPointerOut={() => {
						fileFade.hover(null);
						onHover(null);
					}}
					onClick={(e: ThreeEvent<MouseEvent>) => {
						const i = e.instanceId;
						if (i == null) return;
						e.stopPropagation();

						// Handle double-tap for better mobile UX
						const now = Date.now();
						const lastTap = lastFileTap.current;
						if (lastTap && now - lastTap.time < 300 && lastTap.index === i) {
							// Double tap - open file
							window.open(sourceUrl(chunk.files[i].path), '_blank', 'noopener');
							lastFileTap.current = null;
						} else {
							// Single tap - show preview tooltip on mobile
							const f = chunk.files[i];
							onPreview({
								kind: 'file',
								label: f.label,
								sub: `${f.path} · ${f.n} symbols · Double-tap to open`,
								x: e.nativeEvent.clientX,
								y: e.nativeEvent.clientY,
							});
							lastFileTap.current = { time: now, index: i };
						}
					}}>
					<meshBasicMaterial ref={fileMat} transparent opacity={0} />
				</instancedMesh>
			</group>

			<group ref={symGroup}>
				<lineSegments geometry={symEdgeGeo}>
					<lineBasicMaterial
						vertexColors
						transparent
						opacity={0.22}
						blending={THREE.AdditiveBlending}
						depthWrite={false}
					/>
				</lineSegments>
				<instancedMesh
					ref={symMesh}
					args={[DOT, undefined, chunk.symbols.length]}
					onPointerMove={(e: ThreeEvent<PointerEvent>) => {
						const i = e.instanceId;
						if (i == null) return;
						e.stopPropagation();
						const s = chunk.symbols[i];
						const f = chunk.files[s.f];
						onHover({
							kind: 'symbol',
							label: s.label,
							sub: `${f?.path ?? ''}${s.loc ? ' · ' + s.loc : ''}`,
							x: e.nativeEvent.clientX,
							y: e.nativeEvent.clientY,
						});
					}}
					onPointerOut={() => onHover(null)}
					onClick={(e: ThreeEvent<MouseEvent>) => {
						const i = e.instanceId;
						if (i == null) return;
						e.stopPropagation();
						const s = chunk.symbols[i];
						const f = chunk.files[s.f];
						if (f) window.open(sourceUrl(f.path, s.loc), '_blank', 'noopener');
					}}>
					<meshBasicMaterial ref={symMat} transparent opacity={0} />
				</instancedMesh>
			</group>

			<GraphLabels
				host={labelHost}
				items={fileLabels}
				maxVisible={28}
				opacityRef={fileLabelOp}
			/>
		</>
	);
}
