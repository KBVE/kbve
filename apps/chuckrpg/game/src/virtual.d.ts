/** Where the build put the plans of cuts.bake.ts; made by cuts.vite.ts. */
declare module 'virtual:cuts' {
	const url: string;
	export default url;
}

/** Where the build put each file of public/, or null where they have their own names; made by files.vite.ts. */
declare module 'virtual:files' {
	const built: Record<string, string> | null;
	export default built;
}
