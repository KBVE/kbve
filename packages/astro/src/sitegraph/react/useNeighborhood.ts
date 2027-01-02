import { useCallback, useEffect, useMemo, useState } from 'react';
import { fetchSiteGraph } from './cache';
import type { SiteGraphData } from '../types';
import {
	type GraphNode,
	type GraphLink,
	getNeighborhood,
	buildAdjacency,
} from './graph-core';

export interface Neighborhood {
	graphData: SiteGraphData | null;
	error: string | null;
	retry: () => void;
	nodes: GraphNode[];
	links: GraphLink[];
	adjacency: Map<string, Set<string>>;
	distinctTags: string[];
	distinctRelationships: string[];
}

export function useNeighborhood(
	currentSlug: string,
	depth: number,
	tagOf: (slug: string) => string | null,
	endpoint?: string,
): Neighborhood {
	const [graphData, setGraphData] = useState<SiteGraphData | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [retryNonce, setRetryNonce] = useState(0);

	const retry = useCallback(() => setRetryNonce((n) => n + 1), []);

	useEffect(() => {
		let cancelled = false;
		setError(null);
		fetchSiteGraph(endpoint)
			.then((data) => {
				if (!cancelled) setGraphData(data);
			})
			.catch((err) => {
				if (!cancelled)
					setError(err instanceof Error ? err.message : String(err));
			});
		return () => {
			cancelled = true;
		};
	}, [endpoint, retryNonce]);

	const { nodes, links, adjacency } = useMemo(() => {
		if (!graphData)
			return {
				nodes: [] as GraphNode[],
				links: [] as GraphLink[],
				adjacency: new Map<string, Set<string>>(),
			};
		const result = getNeighborhood(graphData, currentSlug, depth, tagOf);
		return {
			...result,
			adjacency: buildAdjacency(result.links),
		};
	}, [graphData, currentSlug, depth, tagOf]);

	const distinctTags = useMemo(
		() => [
			...new Set(nodes.map((n) => n.tag).filter((t): t is string => !!t)),
		],
		[nodes],
	);
	const distinctRelationships = useMemo(
		() => [
			...new Set(
				links
					.map((l) => l.relationship)
					.filter((r): r is string => !!r),
			),
		],
		[links],
	);

	return {
		graphData,
		error,
		retry,
		nodes,
		links,
		adjacency,
		distinctTags,
		distinctRelationships,
	};
}
