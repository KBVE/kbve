/**
 * Saves the hitch records of a `/play` run as a JSONL file, on `F9`.
 *
 * Only a module built with `clock` writes any (`game/src/hitch.rs`), so on a
 * shipped build the key does nothing.
 */

export const SAVE_KEY = 'F9';

export interface Run {
	/** Of `build.json`. */
	version?: string;
	wasm?: string;
	renderer: string;
}

declare global {
	interface Window {
		/** The build and renderer the page settled on, once it has. */
		rareiconRun?: Run;
		/** A JSON record per frame over budget. */
		rareiconHitches?: string[];
	}
}

/** `hitches-<version>-<wasm hash>-<renderer>`: the run, and nothing of who played it. */
export const run_name = ({ version, wasm, renderer }: Run): string =>
	`hitches-${version ?? 'unversioned'}-${wasm?.match(/\.([0-9a-f]{8})/)?.[1] ?? 'unhashed'}-${renderer}`;

/** False when there is nothing to save. */
export const save = (): boolean => {
	const { rareiconRun: run, rareiconHitches: records } = window;
	if (!run || !records?.length) return false;
	const url = URL.createObjectURL(
		new Blob(
			records.map((record) => `${record}\n`),
			{ type: 'application/x-ndjson' },
		),
	);
	const link = document.createElement('a');
	link.href = url;
	link.download = `${run_name(run)}.jsonl`;
	link.click();
	// Safari reads the blob after the click returns.
	setTimeout(() => URL.revokeObjectURL(url), 60_000);
	return true;
};

export const listen = () =>
	addEventListener('keydown', (event: KeyboardEvent) => {
		if (event.code === SAVE_KEY && !event.repeat) save();
	});
