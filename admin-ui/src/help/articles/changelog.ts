import type { GuideArticle } from '../topics'

export default {
  intro: 'Installation administrators can review the release notes included with the running server.',
  sections: [
    { title: 'Check the installed release', steps: ['Open Admin settings → Installation → Changelog. Compare the version and short build revision with your deployment.', 'Find the Installed badge. Only that release and earlier versions are included. Yanked means the publisher withdrew a release.'] },
    { title: 'Find changes', paragraphs: ['Select a category or search by version, heading or change text. Select All and clear the search to restore the full history. If the installed version has no entry, earlier notes may still be available.'] },
  ],
} satisfies GuideArticle
