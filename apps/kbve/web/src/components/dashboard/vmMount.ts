import { bindOnLoad } from './binder';
import { bindVM } from './vmBind';
import { bindScreen } from './vmScreen';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-vm]', (root) => {
	const offs = [bindVM(root), bindScreen(root)];
	return () => offs.forEach((off) => off());
});
