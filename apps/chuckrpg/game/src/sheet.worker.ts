import type { Spot } from './dungeon';
import { SHEET, WIDE, survey, type Sheet } from './sheet';

/** Which sheet is wanted, and about where. */
export type Asked = { at: Spot; wide: boolean };
export type Drawn = Sheet & { wide: boolean };

onmessage = ({ data: { at, wide } }: MessageEvent<Asked>) => {
	const made: Drawn = { ...survey(at, wide ? WIDE : SHEET), wide };
	postMessage(made, { transfer: [made.data.buffer as ArrayBuffer] });
};
