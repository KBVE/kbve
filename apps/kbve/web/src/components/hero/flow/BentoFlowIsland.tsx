import { useCallback, useEffect, useRef, useState } from 'react';
import {
	ReactFlow,
	Background,
	BackgroundVariant,
	Handle,
	Position,
	applyNodeChanges,
	type Node,
	type NodeProps,
	type Edge,
	type NodeChange,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import {
	$bentoShipment,
	advanceBentoShipment,
} from '@kbve/droid/state/bento';
import { FLOW_ICONS as ICONS, FLOW_STEPS } from './steps';


type PipelineData = {
	label: string;
	meta?: string;
	icon: keyof typeof ICONS;
	accent?: boolean;
	cargo?: string;
};

type PipelineNode = Node<PipelineData, 'pipeline'>;

function PipelineNodeView({ data }: NodeProps<PipelineNode>) {
	return (
		<div
			className="bento-flow-node bento-card"
			data-accent={data.accent ? '' : undefined}>
			<Handle
				type="target"
				position={Position.Left}
				style={{ opacity: 0, pointerEvents: 'none' }}
			/>
			<span className="bento-flow-node__icon bento-icon-tile">
				<svg
					viewBox="0 0 24 24"
					width="16"
					height="16"
					fill="none"
					stroke="currentColor"
					strokeWidth="1.75"
					strokeLinecap="round"
					strokeLinejoin="round"
					aria-hidden="true">
					<path d={ICONS[data.icon]} />
				</svg>
			</span>
			<span className="bento-flow-node__text">
				<span className="bento-flow-node__label">{data.label}</span>
				{data.meta && (
					<span className="bento-flow-node__meta">{data.meta}</span>
				)}
			</span>
			{data.cargo && (
				<span className="bento-flow-node__cargo">{data.cargo}</span>
			)}
			<Handle
				type="source"
				position={Position.Right}
				style={{ opacity: 0, pointerEvents: 'none' }}
			/>
		</div>
	);
}

const nodeTypes = { pipeline: PipelineNodeView };

const POSITIONS: Record<string, { x: number; y: number }> = {
	commit: { x: 0, y: 120 },
	ci: { x: 220, y: 30 },
	tests: { x: 220, y: 210 },
	publish: { x: 460, y: 120 },
	argo: { x: 680, y: 120 },
	live: { x: 900, y: 120 },
};

const initialNodes: PipelineNode[] = FLOW_STEPS.map(({ id, ...data }) => ({
	id,
	type: 'pipeline',
	position: POSITIONS[id] ?? { x: 0, y: 0 },
	data,
}));

const edgeStyle = {
	stroke: 'color-mix(in srgb, var(--sl-color-accent-high) 55%, transparent)',
	strokeWidth: 1.5,
};

const initialEdges: Edge[] = [
	{
		id: 'e1',
		source: 'commit',
		target: 'ci',
		animated: true,
		style: edgeStyle,
	},
	{
		id: 'e2',
		source: 'commit',
		target: 'tests',
		animated: true,
		style: edgeStyle,
	},
	{
		id: 'e3',
		source: 'ci',
		target: 'publish',
		animated: true,
		style: edgeStyle,
	},
	{
		id: 'e4',
		source: 'tests',
		target: 'publish',
		animated: true,
		style: edgeStyle,
	},
	{
		id: 'e5',
		source: 'publish',
		target: 'argo',
		animated: true,
		style: edgeStyle,
	},
	{
		id: 'e6',
		source: 'argo',
		target: 'live',
		animated: true,
		style: edgeStyle,
	},
];

const PULSE_STEPS: string[][] = [
	['commit'],
	['ci', 'tests'],
	['publish'],
	['argo'],
	['live'],
	[],
];

export default function BentoFlowIsland() {
	const [nodes, setNodes] = useState(initialNodes);
	const [activeIds, setActiveIds] = useState<string[]>([]);
	const [cargo, setCargo] = useState<string | null>(null);
	const [tabs, setTabs] = useState<
		Array<{ id: number; word: string; running: boolean }>
	>([]);
	const wrapRef = useRef<HTMLDivElement>(null);

	const onNodesChange = useCallback(
		(changes: NodeChange<PipelineNode>[]) =>
			setNodes((nds) => applyNodeChanges(changes, nds)),
		[],
	);

	useEffect(() => {
		const reduced = window.matchMedia(
			'(prefers-reduced-motion: reduce)',
		).matches;
		if (reduced) return;

		let step = -1;
		let running: { id: number; word: string } | null = null;
		const pending: Array<{ id: number; word: string }> = [];
		let lastRun = performance.now();

		const syncTabs = () =>
			setTabs([
				...(running
					? [{ id: running.id, word: running.word, running: true }]
					: []),
				...pending.map((p) => ({
					id: p.id,
					word: p.word,
					running: false,
				})),
			]);

		const unsubShipments = $bentoShipment.listen((shipment) => {
			if (shipment?.stage !== 'arrived') return;
			if (pending.length < 3) {
				pending.push({ id: shipment.id, word: shipment.word });
				syncTabs();
			} else {
				advanceBentoShipment(shipment.id, 'dropped');
			}
		});

		const id = setInterval(() => {
			if (step === -1) {
				const idleFor = performance.now() - lastRun;
				const nextShipment = pending.shift();
				if (nextShipment) {
					running = nextShipment;
					setCargo(nextShipment.word);
					step = 0;
					syncTabs();
				} else if (idleFor > 12_000) {
					running = null;
					setCargo(null);
					step = 0;
				} else {
					return;
				}
			}
			setActiveIds(PULSE_STEPS[step]);
			step++;
			if (step >= PULSE_STEPS.length) {
				step = -1;
				lastRun = performance.now();
				if (running) {
					advanceBentoShipment(running.id, 'delivered');
					running = null;
					syncTabs();
				}
				setCargo(null);
			}
		}, 900);

		return () => {
			clearInterval(id);
			unsubShipments();
		};
	}, []);

	const renderedNodes = nodes.map((n) => {
		const active = activeIds.includes(n.id);
		return {
			...n,
			className: active ? 'bento-flow-node--active' : '',
			data:
				active && cargo
					? { ...n.data, cargo }
					: { ...n.data, cargo: undefined },
		};
	});

	return (
		<div ref={wrapRef} style={{ width: '100%', height: '100%' }}>
			{tabs.length > 0 && (
				<div className="bento-flow__tabs" aria-label="Workflow queue">
					{tabs.map((t) => (
						<span
							key={t.id}
							className={
								'bento-flow__tab bento-chip' +
								(t.running ? ' is-running' : '')
							}>
							<span
								className="bento-flow__tab-dot"
								aria-hidden="true"
							/>
							WF #{t.id} · <strong>{t.word}</strong>
						</span>
					))}
				</div>
			)}
			<ReactFlow
				nodes={renderedNodes}
				edges={initialEdges}
				nodeTypes={nodeTypes}
				onNodesChange={onNodesChange}
				fitView
				fitViewOptions={{ padding: 0.15 }}
				nodesConnectable={false}
				zoomOnScroll={false}
				panOnScroll={false}
				zoomOnDoubleClick={false}
				preventScrolling={false}
				proOptions={{ hideAttribution: true }}
				style={{ backgroundColor: 'transparent' }}>
				<Background
					variant={BackgroundVariant.Dots}
					gap={22}
					size={1}
					color="color-mix(in srgb, var(--sl-color-white) 12%, transparent)"
				/>
			</ReactFlow>
		</div>
	);
}
