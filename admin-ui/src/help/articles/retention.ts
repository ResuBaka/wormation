import type { GuideArticle } from '../topics'

export default {
  intro: 'Control the lifetime of execution details and saved revisions in the current tenant.',
  sections: [
    { title: 'Choose limits', paragraphs: ['An upgraded tenant keeps its combined age and count until an administrator confirms adoption. Review the proposed limits and use Override to edit individual values. Successful snapshots and failed or cancelled snapshots then have separate limits.', 'The first limit reached expires details. Storage budgets in decimal MB or GB can shorten both histories. Cleanup starts with the oldest snapshots after size accounting completes. The estimate excludes indexes and unused disk space.'] },
    { title: 'Review the impact', paragraphs: ['Use the size list to open a flow and change only its inherited fields. Tenant storage still applies. Published and draft versions survive revision cleanup. Shortening a limit can permanently remove restore points and snapshots during the next cleanup. Statistics remain until permanent flow deletion.'] },
  ],
} satisfies GuideArticle
