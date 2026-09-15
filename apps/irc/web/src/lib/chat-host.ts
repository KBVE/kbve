import { registerChatHost } from '@kbve/astro/components/chat';
import { bootChat } from './boot';
import { authBridge } from './supa';

registerChatHost({
	boot: bootChat,
	authBridge,
});
