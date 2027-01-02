export interface SiteGraphNode {
	title: string;
	links: string[];
	backlinks: string[];
	edges?: Record<string, string>;
}

export type SiteGraphData = Record<string, SiteGraphNode>;

export interface SiteGraphEntry {
	id: string;
	body?: string;
	data: Record<string, unknown>;
}

export interface ExtractorResult {
	links: string[];
	edges?: Record<string, string>;
}

export type Extractor = (
	entry: SiteGraphEntry,
	currentSlug: string,
) => ExtractorResult;
