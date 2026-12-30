import { bindOnLoad } from './binder';
import { bindStorage } from './storageBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-storage]', (root) => bindStorage(root));
