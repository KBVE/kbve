// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { cleanup, render, screen, fireEvent } from '@testing-library/react';
import '@testing-library/jest-dom/vitest';
import MonorepoGraphExplorer from './MonorepoGraphExplorer';
import { useMonorepoGraph } from './useMonorepoGraph';

vi.mock('./useMonorepoGraph', async (orig) => ({
	...(await orig<typeof import('./useMonorepoGraph')>()),
	useMonorepoGraph: vi.fn(),
}));

vi.mock('@react-three/fiber', () => ({
	Canvas: ({ children }: { children: React.ReactNode }) => (
		<div data-testid="canvas">{children}</div>
	),
}));

const scene = vi.fn((_props: Record<string, unknown>) => null);
vi.mock('./TieredGraphScene', () => ({
	default: (props: Record<string, unknown>) => scene(props),
}));

const dirs = Array.from({ length: 10 }, (_, i) => ({
	id: `crates__c${i}`,
	label: `crates/c${i}`,
	x: i,
	y: i,
	r: 10,
	n: 100 * i,
	files: i,
	c: i,
}));

function withGraph(over: Partial<ReturnType<typeof useMonorepoGraph>> = {}) {
	vi.mocked(useMonorepoGraph).mockReturnValue({
		overview: {
			meta: {
				dirs: 97,
				files: 3295,
				symbols: 48065,
				dirEdges: 253,
				built_at_commit: '830b313a0000',
				built_at: new Date(Date.now() - 5 * 3.6e6).toISOString(),
				scale: 1,
				relations: [],
			},
			dirs,
			dirEdges: [],
		},
		loading: false,
		error: null,
		loadDir: vi.fn(),
		getChunk: vi.fn(() => null),
		...over,
	});
}

describe('MonorepoGraphExplorer', () => {
	beforeEach(() => {
		scene.mockClear();
		withGraph();
	});
	afterEach(cleanup);

	it('shows the build it was drawn from and how old it is', () => {
		render(<MonorepoGraphExplorer />);
		expect(screen.getByText('830b313a')).toBeInTheDocument();
		expect(screen.getByText(/5h ago/)).toBeInTheDocument();
		expect(screen.getByText('48,065')).toBeInTheDocument();
	});

	it('hands the scene a zoom readout instead of a state setter', () => {
		render(<MonorepoGraphExplorer />);
		const props = scene.mock.calls[0][0];
		expect(props.zoomReadout).toHaveProperty('current');
		expect(props).not.toHaveProperty('onZoomChange');
	});

	it('switches colour mode', () => {
		render(<MonorepoGraphExplorer />);
		fireEvent.click(screen.getByRole('button', { name: 'Community' }));
		expect(screen.getByRole('button', { name: 'Community' })).toHaveAttribute(
			'aria-pressed',
			'true',
		);
		expect(scene.mock.lastCall?.[0].colorMode).toBe('community');
	});

	it('caps search results at eight and clears the box on pick', () => {
		render(<MonorepoGraphExplorer />);
		const input = screen.getByLabelText('Search directory') as HTMLInputElement;
		fireEvent.change(input, { target: { value: 'crates/' } });
		const hits = screen.getAllByRole('button', { name: /crates\/c\d/ });
		expect(hits).toHaveLength(8);
		fireEvent.click(hits[2]);
		expect(input.value).toBe('');
		expect(scene.mock.lastCall?.[0].focusRequest).toMatchObject({
			id: 'crates__c2',
		});
	});

	it('opens help with ? and closes it and the panel with Escape', () => {
		render(<MonorepoGraphExplorer />);
		fireEvent.keyDown(window, { key: '?' });
		expect(screen.getByRole('dialog', { name: 'Help' })).toBeInTheDocument();
		fireEvent.keyDown(window, { key: 'Escape' });
		expect(screen.queryByRole('dialog', { name: 'Help' })).toBeNull();
	});

	it('ignores shortcuts typed into the search box', () => {
		render(<MonorepoGraphExplorer />);
		fireEvent.keyDown(screen.getByLabelText('Search directory'), { key: '?' });
		expect(screen.queryByRole('dialog', { name: 'Help' })).toBeNull();
	});

	it('zoom buttons and keys reach the scene', () => {
		render(<MonorepoGraphExplorer />);
		fireEvent.click(screen.getByLabelText('Zoom in'));
		expect(scene.mock.lastCall?.[0].zoomTrigger).toMatchObject({ delta: 1.3 });
		fireEvent.keyDown(window, { key: '-' });
		expect(scene.mock.lastCall?.[0].zoomTrigger).toMatchObject({ delta: 0.7 });
	});

	it('writes the tooltip without re-rendering the scene', () => {
		render(<MonorepoGraphExplorer />);
		const onHover = scene.mock.lastCall?.[0].onHover as (h: unknown) => void;
		const renders = scene.mock.calls.length;
		onHover({ kind: 'file', label: 'a.ts', sub: 'src/a.ts', x: 10, y: 20 });
		onHover({ kind: 'file', label: 'a.ts', sub: 'src/a.ts', x: 11, y: 21 });
		const tip = document.getElementById('kb-tip')!;
		expect(tip.hidden).toBe(false);
		expect(tip).toHaveClass('mgx-tip');
		expect(tip).toHaveTextContent('a.ts');
		expect(tip.querySelector('.kb-tip__body')?.firstElementChild).toHaveClass(
			'mgx__kind--file',
		);
		expect(scene.mock.calls.length).toBe(renders);
		onHover(null);
		expect(tip.hidden).toBe(true);
	});

	it('shows loading and error states', () => {
		withGraph({ overview: null, loading: true });
		const { rerender } = render(<MonorepoGraphExplorer />);
		expect(screen.getByText('Loading monorepo graph…')).toBeInTheDocument();
		withGraph({ overview: null, error: 'HTTP 502' });
		rerender(<MonorepoGraphExplorer />);
		expect(
			screen.getByText(/Failed to load graph: HTTP 502/),
		).toBeInTheDocument();
	});
});

describe('the published overlay', () => {
	const published = { 'schemas/proto': '/git/kbve/proto/' };

	it('marks a bubble at, under or above a published folder', async () => {
		const { publicCopy } = await import('./MonorepoGraphExplorer');
		expect(publicCopy('schemas/proto', published)?.href).toBe(
			'/git/kbve/proto/',
		);
		expect(publicCopy('schemas/proto/kbve', published)?.path).toBe(
			'schemas/proto',
		);
		expect(publicCopy('schemas', published)?.path).toBe('schemas/proto');
		expect(publicCopy('schemas/sql', published)).toBeNull();
		expect(publicCopy('schemas/protobuf', published)).toBeNull();
	});

	it('finds the bubble a folder lives in, deepest first', async () => {
		const { dirFor } = await import('./MonorepoGraphExplorer');
		const dirs = [
			{ label: 'schemas' },
			{ label: 'schemas/proto' },
			{ label: 'apps/kbve' },
		];
		expect(dirFor(dirs, 'schemas/proto')?.label).toBe('schemas/proto');
		expect(dirFor(dirs, 'schemas/proto/kbve/item')?.label).toBe(
			'schemas/proto',
		);
		expect(dirFor(dirs, 'apps')?.label).toBe('apps/kbve');
		expect(dirFor(dirs, 'crates')).toBeUndefined();
	});
});
