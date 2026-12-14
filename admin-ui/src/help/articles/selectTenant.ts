import type { GuideArticle } from '../topics'

export default {
  intro: 'Choose which workspace to open for this session. Check the slug and your role if two tenants have similar names.',
  sections: [
    { title: 'Open a tenant', steps: ['With more than five tenants, search by name, slug, description or tag.', 'Select a card to continue to the requested page. To return here later, choose All tenants in the tenant switcher.'] },
    { title: 'If a tenant is unavailable', paragraphs: ['For SSO required, sign in through your organization. If no tenant is assigned, ask an administrator for an invitation. After your access changes, select Refresh tenants. Sign out to use another account.'] },
  ],
} satisfies GuideArticle
