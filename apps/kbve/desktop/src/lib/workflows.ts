/** The MR number in a review-limit item's id, `review:<repo>!<n>`. */
export function mrNumber(id: string): number | null {
	const m = /^review:.+!(\d+)$/.exec(id);
	return m ? Number(m[1]) : null;
}
