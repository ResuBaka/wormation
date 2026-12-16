import type { GuideArticle } from '../topics'

export default {
  intro: 'Find the open-source components shipped with this version of Wormation. You can open this page from Sign in, the Account menu or the Quick Menu.',
  sections: [
    { title: 'Find a notice', steps: ['Search by name, license or copyright holder. Choose a scope and a license to narrow the results.', 'Expand a component to read its terms and any additional notices. Search for Feather to see which Lucide icons use the MIT license.'] },
    { title: 'Keep a copy', paragraphs: ['Download the full text for all components, regardless of your filters. Notices are generated for the release architecture, so different builds can list different components. Each Wormation Docker image also contains /licenses/THIRD_PARTY_LICENSES.txt and /licenses/LICENSE. Operating system package records are separate.'] },
  ],
} satisfies GuideArticle
