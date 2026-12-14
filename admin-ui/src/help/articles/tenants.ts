import { cliReference, type GuideArticle } from '../topics'

export default {
  intro: 'Find tenants on this installation and create a separate workspace for another team.',
  sections: [
    { title: 'Find or create a tenant', steps: ['Filter by name, slug, description or tag.', 'Enter a name and a permanent slug. Optionally add a description, comma-separated tags and an icon. Select Create tenant. To upload a logo, open Tenant profile in the new workspace.'] },
    { title: 'Work in the right tenant', paragraphs: ['Tenant workflows, credentials, tables, and other resources are separate. Use the tenant switcher for tenants you belong to. Manage a tenant’s membership from Team after selecting it.'] },
    { title: 'Manage tenants from a terminal', paragraphs: ['Use wormationctl tenant list or tenant create with your local sign-in email. Listing all tenants and creating a tenant require installation administrator access.'], links: [cliReference] },
  ],
} satisfies GuideArticle
