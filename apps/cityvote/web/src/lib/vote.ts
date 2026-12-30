export interface Tally {
	yes: number;
	no: number;
	abstain: number;
	absent: number;
}

export type Side = keyof Tally;

export const SIDES: { key: Side; name: string }[] = [
	{ key: 'yes', name: 'Yes' },
	{ key: 'no', name: 'No' },
	{ key: 'abstain', name: 'Abstained' },
	{ key: 'absent', name: 'Absent' },
];

// A side is a count, or the names when the roll call is known.
export type Cast = number | string[];

const count = (c: Cast | undefined) => (Array.isArray(c) ? c.length : (c ?? 0));

export function tally(cast: Partial<Record<Side, Cast>>): Tally {
	const t = { yes: count(cast.yes), no: count(cast.no), abstain: count(cast.abstain), absent: count(cast.absent) };
	if (t.yes + t.no === 0) throw new Error('VoteResult: no votes were given');
	const names = Object.values(cast).flatMap((c) => (Array.isArray(c) ? c : []));
	const twice = names.find((n, i) => names.indexOf(n) !== i);
	if (twice) throw new Error(`VoteResult: ${twice} is listed twice`);
	return t;
}
