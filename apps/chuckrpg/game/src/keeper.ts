import { words } from './words';

/** What bringing back one of the dead costs, in coins. */
export const PRICE = 20;

/** What is being said, and what can be answered, by the keys. */
export interface Talk {
	name: string;
	line: string;
	choices: [key: string, what: string][];
}

const say = (line: string, ...choices: Talk['choices']): Talk => ({ name: words('names.keeper'), line, choices: [...choices, ['E', words('talk.leave')]] });

/** What he says to someone who has lost `lost` of their allies and has `purse` coins. */
export function greet(lost: number, purse: number): Talk {
	if (!lost) return say(words('talk.keeper.none'));
	if (purse < PRICE) return say(words('talk.keeper.poor', { count: lost, price: PRICE, purse }));
	return say(words('talk.keeper.offer', { count: lost, price: PRICE }), ...Array.from({ length: Math.min(lost, Math.floor(purse / PRICE)) }, (_, i): [string, string] => [String(i + 1), words('talk.keeper.bring', { count: i + 1, price: PRICE * (i + 1) })]));
}

/** What he says once `many` have been paid for and `left` stay. */
export const paid = (many: number, left: number): Talk => say(words(many > 1 ? 'talk.keeper.done_both' : left ? 'talk.keeper.done_one_stays' : 'talk.keeper.done'));
