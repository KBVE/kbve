import { bindOnLoad } from './binder';
import { bindCube } from './cubeBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-cube]', (root) => bindCube(root));
