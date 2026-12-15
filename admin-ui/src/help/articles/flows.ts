import type { GuideArticle } from '../topics'

export default {
  intro: 'Find and organize workflows in the current tenant, or start building a new one.',
  sections: [
    {
      title: 'Create or import a flow',
      steps: [
        'Select New flow to open an editor with a Start node. Open an existing flow by selecting its name.',
        'Use Import JSON for a flow or flow bundle file. Imported flows are drafts; review them in the editor before you publish or activate them.',
        'If a bundle credential has no unique match by name and type, the draft opens with a warning on the affected node. Double-click the node and choose or create a credential, then save the draft.',
      ],
    },
    {
      title: 'Find and organize flows',
      paragraphs: [
        'Use Quick menu in the header or press Ctrl+K (⌘+K on macOS) to see Flow list actions. New flow and New folder use the current folder. Select several flows to make Move selected flows available, or choose Clear filters to reset the list.',
        'Search by name, browse folders, or use the available filters. Use Save view to return to a particular set of filters.',
        'In both Folders and Flat list, the icon next to a flow name identifies the flow. Expand its sub-flow links to see the other flows it calls.',
        'Select a tag in the Tags column to filter the list. When a flow has more tags than shown, open its + count to see and select the rest.',
        'Use the row actions or select several flows to organize them together. Choose Archive to find flows taken out of normal use.',
      ],
    },
    {
      title: 'Choose a flow icon',
      steps: [
        'If you can edit flows, open a standalone flow’s row actions and choose Edit icon.',
        'Choose Icons or Emoji, then open All topics and type to find a topic. You can also search for a symbol directly. Choose Default flow icon to reset it.',
        'Choose Save. The icon appears in Flows and in the editor header immediately; you do not need to publish the flow.',
      ],
    },
    {
      title: 'Check published flows',
      paragraphs: [
        'Operators and higher roles can choose Flow health next to Archive to check published versions, triggers, dependencies, and recent production activity, including for inactive flows.',
        'Editors and higher roles can use Export published flows on the Flow health page to download a bundle of published versions.',
      ],
    },
  ],
} satisfies GuideArticle
