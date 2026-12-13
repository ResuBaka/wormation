import type { GuideArticle } from '../topics'

export default {
  intro: 'Tenant administrators and owners can configure the Flow assistant for editors in the active tenant.',
  sections: [
    {
      title: 'Enable the assistant and choose its model',
      steps: [
        'In the account menu, open Admin settings and select Flow assistant.',
        'Choose an AI provider credential. Use Find models to choose a chat model or enter its exact model ID under Default model.',
        'Turn on Enable Flow assistant and select Save settings. Editors can then open the sparkles button in the flow editor.',
      ],
      paragraphs: ['The assistant is off for new tenants. It uses the model you choose here; it does not automatically pick a model. These settings apply to the flow editor. AI nodes and Workflow Chat use their own configuration.'],
    },
    {
      title: 'Control run samples or turn off the assistant',
      paragraphs: [
        'Turn on Share a run input sample to let the assistant send a small input sample from the selected node to the model. This is off by default. Run statuses, error messages, and timing can still be shared.',
        'To stop new requests, turn off Enable Flow assistant and save. Requests that were already accepted can finish. Your provider and model stay saved for when you turn the assistant back on.',
      ],
    },
  ],
} satisfies GuideArticle
