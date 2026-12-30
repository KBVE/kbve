import { commands } from '@/bindings';
import { loadCheckout, saveCheckout } from './forgeCache';

/** The local clone of `repo`: the saved one, else the first the backend finds. */
export async function resolveCheckout(repo: string): Promise<string | null> {
	const saved = await loadCheckout(repo);
	if (saved) return saved;
	const found = await commands.suggestLocalRepoPath(repo).catch(() => []);
	if (!found[0]) return null;
	void saveCheckout(repo, found[0]);
	return found[0];
}
