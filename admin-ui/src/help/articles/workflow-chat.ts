import type { GuideArticle } from '../topics'

export default {
  intro: 'Send a message to an active, published workflow and read its reply. Each message starts one run.',
  sections: [
    {
      title: 'Start or reopen a conversation',
      steps: [
        'Select New conversation, choose a workflow, then enter a message and select Send.',
        'Wait for the reply before sending another message. A failed or cancelled run shows an error in the conversation.',
        'Select a conversation under Your conversations to continue where you left off. Only you can open it in Workflow Chat.',
      ],
      paragraphs: ['Conversations hold up to 32 messages and expire 30 days after your last message. An inactive workflow keeps its existing transcript but cannot accept new messages.'],
    },
    {
      title: 'Make a workflow available in chat',
      steps: [
        'Add a Conversation Trigger to a standalone flow. It supplies message and conversationId to the first step.',
        'Connect the trigger to one enabled Reply to Conversation node, directly or through other steps. Set Reply to plain text or to an expression that reads text from its input item.',
        'Publish and activate the workflow, then choose it in Workflow Chat.',
      ],
      paragraphs: ['For optional AI Agent memory, set its Session key to the conversationId from the trigger. Keep that ID available when you map inputs between nodes.'],
    },
  ],
} satisfies GuideArticle
