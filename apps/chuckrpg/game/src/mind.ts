/** What someone is doing, one bit each, so that a rule can name several. */
export const State = { Idle: 1, Follow: 2, Hunt: 4, Guard: 8, Strike: 16, Reel: 32, Dodge: 64, Fetch: 128, Hurl: 256, Temper: 512, Shoot: 1024 } as const;
export type State = (typeof State)[keyof typeof State];
const ANY = 2047;

/** What holds for them this frame, one bit each. */
export const Sense = {
	/** There is someone they are after. */
	Prey: 1,
	Sees: 2,
	/** Near enough to stand on guard, and near enough to strike. */
	Close: 4,
	Near: 8,
	Rested: 16,
	Armed: 32,
	/** It is theirs to strike: only so many go at one body at once. */
	Turn: 64,
	Struck: 128,
	Danger: 256,
	/** What they are doing is not over. */
	Busy: 512,
	/** There is someone to keep up with. */
	Called: 1024,
	/** There is a torch to be had, and it is theirs. */
	Lure: 2048,
	/** They have one, mean to throw it, and are as far off as that takes. */
	Aims: 4096,
	/** Their sword is cold, they have a torch to heat it over, and whom they are after is far enough off for that. */
	Cold: 8192,
	/** They have a bow, and whom they are after is far enough off for it. */
	Ranged: 16384,
} as const;

const { Idle, Follow, Hunt, Guard, Strike, Reel, Dodge, Fetch, Hurl, Temper, Shoot } = State;
const { Prey, Sees, Close, Near, Rested, Armed, Turn, Struck, Danger, Busy, Called, Lure, Aims, Cold, Ranged } = Sense;

/** The states it goes from, all the senses it takes, and the state it goes to. The first that holds is taken. */
const RULES: [from: number, takes: number, to: State][] = [
	[ANY, Struck, Reel],
	[Reel, Busy, Reel],
	[ANY, Danger, Dodge],
	[Dodge, Busy, Dodge],
	[Strike, Busy | Armed, Strike],
	[Hurl, Busy | Armed, Hurl],
	[Shoot, Busy | Armed, Shoot],
	[Fetch, Busy | Armed, Fetch],
	[ANY, Prey | Sees | Armed | Cold, Temper],
	[ANY, Prey | Sees | Near | Rested | Armed | Turn, Strike],
	[ANY, Prey | Sees | Rested | Armed | Turn | Aims, Hurl],
	[ANY, Prey | Sees | Rested | Armed | Ranged, Shoot],
	[ANY, Prey | Sees | Ranged, Guard],
	[ANY, Prey | Armed | Lure, Fetch],
	[ANY, Called | Armed | Lure, Fetch],
	[ANY, Prey | Sees | Rested | Armed | Turn, Hunt],
	[ANY, Prey | Sees | Close, Guard],
	[ANY, Prey, Hunt],
	[ANY, Called, Follow],
	[ANY, 0, Idle],
];

export const next = (state: State, senses: number): State => RULES.find(([from, takes]) => state & from && (senses & takes) === takes)![2];
