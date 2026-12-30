import { bindOnLoad } from './binder';
import { bindAgentQueue } from './agentQueueBind';

bindOnLoad('[data-agent-queue]', (root) => bindAgentQueue(root));
