/** What is held as a staff is, and the wand, which only ever looses its one spell. */
export const STAVES = ['ash-staff', 'ember-staff', 'rime-staff', 'wardens-staff', 'ice-shard-wand'] as const;
export type StaffRef = (typeof STAVES)[number];
export const WAND = 'ice-shard-wand' satisfies StaffRef;
/** The spell that is in it. */
export const WANDS = 'ice-shard';
export const isStaff = (ref: string | null | undefined): ref is StaffRef => STAVES.includes(ref as StaffRef);
export const poled = (ref: StaffRef | null): 'staff' | 'wand' | null => (ref === WAND ? 'wand' : ref && 'staff');
