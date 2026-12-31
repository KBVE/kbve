import type { Ref } from './pack';
import { npcdb } from './rows';

/** The one who lies in a coffin of the crypt and has the dead fight for them. */
const ROW = npcdb['barrow-necromancer'];
const ENDS = ',necromancer';
/** What the id of one raised by them ends in, after that of the body it was. The zone knows both this and `ENDS`. */
const UP = '^';
/** How often a body gets up again. */
const TIMES = 2;
/** The same of one who came out of another coffin, after that of the coffin. */
const LAIN = 'c';

export const lord = (bx: number, bz: number): string => `${bx},${bz}${ENDS}`;
export const rival = (id: string): boolean => id.endsWith(ENDS);

export const roused = (id: string): string => id + UP;
export const lain = (prop: string): string => prop + LAIN;
/** Whose body it is that was raised, or null of one who was not. */
export const bodyOf = (id: string): string | null => (id.endsWith(UP) ? id.slice(0, -1) : null);
/** Whoever it was before it was ever raised. */
export const first = (id: string): string => id.replace(/\^+$/, '');
/** Whether a necromancer had one get up. */
export const theirs = (id: string): boolean => /\^$|,\d+c$/.test(id);
/** Whether a body can be raised by one, by its id. */
export const rises = (id: string): boolean => !rival(id) && id.length - first(id).length < TIMES;

/** How much harder to bring down one is than those who live there. */
export const TOUGH = ROW.stats.hp / npcdb['barrow-bandit'].stats.hp;
export const SPEARS = ROW.abilities.find((a) => a.id === 'bone-spear')!.damage;
/** One of these is always on them. */
export const KEEPS: readonly Ref[] = ['bone-ring', 'knucklebone-necklace'];

/** How long it stands firm after a blow has put it off, in seconds. */
export const POISE = 4;
