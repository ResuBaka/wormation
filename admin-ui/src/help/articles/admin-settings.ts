import type { GuideArticle } from '../topics'

export default {
  intro: 'Open Admin settings from the account menu to manage settings for the active tenant or for the whole installation.',
  sections: [
    { title: 'Identify your tenant', paragraphs: ['Use Tenant profile to edit the active tenant’s name, description, tags, icon and logo. The slug stays fixed.'] },
    { title: 'Find the right section', paragraphs: ['Use the settings navigation. On a narrow display select Admin settings to show the section list. Team, Plugins, Environment variables, Git sync, MCP workflow endpoints, Flow assistant, OAuth apps, and Secret managers apply to the active tenant.'] },
    { title: 'Understand what you can see', paragraphs: ['Tenant administrators and owners see tenant settings. Installation administrators see installation-wide sections such as Authentication, System overview, Changelog, Workers, and Tenants. The menu shows only the sections you can open. Check the active tenant before changing tenant settings.'] },
  ],
} satisfies GuideArticle
