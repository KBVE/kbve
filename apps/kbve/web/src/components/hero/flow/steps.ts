/** The pipeline as six steps, shared by the drawn flow and the list that
 *  stands in for it on narrow screens. */
export const FLOW_ICONS: Record<string, string> = {
	git: 'M6 3a3 3 0 1 0 0 6 3 3 0 0 0 0-6zm0 6v6m0 0a3 3 0 1 0 0 6 3 3 0 0 0 0-6zm12-9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zm0 6a9 9 0 0 1-9 9',
	build: 'M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z',
	test: 'M9 11l3 3L22 4M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11',
	publish:
		'M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16zM3.3 7l8.7 5 8.7-5M12 22V12',
	deploy: 'M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8M21 3v5h-5',
	live: 'M12 22c5.523 0 10-4.477 10-10S17.523 2 12 2 2 6.477 2 12s4.477 10 10 10zM2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z',
};

export interface FlowStep {
	id: string;
	label: string;
	meta: string;
	icon: keyof typeof FLOW_ICONS;
	accent?: boolean;
}

export const FLOW_STEPS: FlowStep[] = [
	{ id: 'commit', label: 'git push', meta: 'to main', icon: 'git' },
	{ id: 'ci', label: 'moon build', meta: 'affected only', icon: 'build' },
	{ id: 'tests', label: 'CI checks', meta: 'tests + lint', icon: 'test' },
	{ id: 'publish', label: 'Publish', meta: 'images + packages', icon: 'publish' },
	{ id: 'argo', label: 'ArgoCD', meta: 'cluster sync', icon: 'deploy' },
	{ id: 'live', label: 'kbve.com', meta: 'production', icon: 'live', accent: true },
];
