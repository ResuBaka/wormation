import type { GuideArticle } from '../topics'

export default {
  intro: 'Send a message to an active, published workflow and read its reply. Each message starts one run.',
  sections: [
    {
      title: 'Start or reopen a conversation',
      steps: [
        'Select New conversation, choose a workflow, then enter a message.',
        'Select Send, or press Ctrl+Enter (⌘+Enter on macOS) while typing your message. Enter by itself starts a new line.',
        'Wait for the reply before sending another message. A failed or cancelled run shows an error in the conversation.',
        'Select a conversation under Your conversations to continue where you left off. Only you can open it in Workflow Chat.',
      ],
      paragraphs: [
        'Workflow replies display Markdown, including headings, lists, tables, links, and code. HTML appears as text, and images show their descriptions.',
        'Conversations hold up to 32 messages and expire 30 days after your last message. An inactive workflow keeps its existing transcript but cannot accept new messages.',
      ],
    },
    {
      title: 'Delete a conversation',
      steps: [
        'Open a conversation under Your conversations.',
        'Select Delete conversation in the conversation header and confirm.',
      ],
      paragraphs: ['Only the person who started the conversation can delete it. This permanently deletes the chat transcript. Workflow runs already started can finish, and execution history and AI Agent memory follow their own retention rules.'],
    },
    {
      title: 'Make a workflow available in chat',
      steps: [
        'Add a Conversation Trigger to a standalone flow. It supplies message and conversationId to the first step.',
        'Connect the trigger to one enabled Reply to Conversation node, directly or through other steps. Set Reply to text or Markdown, or use an expression that returns it from the input item.',
        'Publish and activate the workflow, then choose it in Workflow Chat.',
      ],
    },
    {
      title: 'Map chat fields and enable agent memory',
      steps: [
        'Open a node downstream of the Conversation Trigger. Under Input → Trigger input, choose or drag message or conversationId to an expression-capable parameter. The original chat fields are available even if earlier nodes changed the current item.',
        'Choose Generate example to preview a test message and conversation ID. Choose Load input when you want to run the upstream steps with that sample without adding a real Workflow Chat message.',
        'On an AI Agent with a blank Session key, select Remember this conversation. Save and publish the draft to use memory in Workflow Chat.',
      ],
      paragraphs: ['The agent stores its last ten exchanges per conversation. It starts remembering after you enable memory; it does not import previous transcript messages.'],
    },
  ],
} satisfies GuideArticle
