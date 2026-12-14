import type { GuideArticle } from '../topics'

export default {
  intro: 'Use the header and account menu to change your working context and personal appearance.',
  sections: [
    { title: 'Compare workspaces', paragraphs: ['Choose All tenants in the tenant switcher to compare logos, roles and tags. Tenants marked SSO required need a new sign-in through your organization.'] },
    {
      title: 'Open the Quick menu',
      paragraphs: [
        'Select Quick menu in the header or press Ctrl+K (⌘+K on macOS). The menu starts with actions for the current page and shortcuts to other pages. Use the arrow keys to select an action, Enter to open it, and Escape to close the menu.',
        'Type to filter actions and find flows, folders, installed packages, package drafts, tables, or credentials in the active tenant. Paste a full run ID to find an execution. Use the resource-kind filter to narrow results. The menu shows only resources you have permission to open.',
      ],
    },
    { title: 'Switch tenants', paragraphs: ['If you belong to several tenants, choose Switch tenant in the Quick menu and select another tenant. You can also use the existing header or account-menu switcher. Wormation opens Flows in the new tenant. Save edits before switching.'] },
    { title: 'Change your theme or sign out', paragraphs: ['Choose Appearance to change the theme for this browser. Wormatia is available under both Light scheme and Dark scheme. Choose Log out to end the current session.'] },
  ],
} satisfies GuideArticle
