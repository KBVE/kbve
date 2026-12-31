/** A facing within one turn, however often one has gone round, or 0 for what is none. Radians. */
export const heading = (yaw: number): number => (Number.isFinite(yaw) ? Math.atan2(Math.sin(yaw), Math.cos(yaw)) : 0);
