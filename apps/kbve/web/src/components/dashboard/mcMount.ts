import { bindOnLoad } from './binder';
import { bindMc } from './mcBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-mc]', (root) => bindMc(root));
