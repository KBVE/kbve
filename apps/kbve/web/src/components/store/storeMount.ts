import { bindOnLoad } from '../dashboard/binder';
import { bindStore } from './storeBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-store]', (root) => bindStore(root));
