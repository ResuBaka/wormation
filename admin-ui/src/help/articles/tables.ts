import type { GuideArticle } from '../topics'

export default {
  intro: 'Browse tenant tables that you can use both in the Admin UI and from an Internal Table node in a workflow.',
  sections: [
    { title: 'Open or create a table', steps: ['Select the name of an existing table to open its rows and columns.', 'If you can manage tables, choose New table, enter a name, and optionally search for an icon. Choose Save. Use Edit table in the table actions to change the icon or return to the default.'] },
    { title: 'Choose column types', paragraphs: ['Choose a type that fits the value. Rating stores a score, Color stores a hex value, Checkbox presents a Yes / No field, and Single select stores one predefined option. Use Link to table for a relationship.'] },
  ],
} satisfies GuideArticle
