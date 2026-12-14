import type { GuideArticle } from '../topics'

export default {
  intro: 'Installation administrators can review the release notes included with the running server.',
  sections: [
    { title: 'Review available updates', paragraphs: ['Follow the update count in the header or select Check now. Available updates are separate from installed history. Stable builds skip prereleases and the count excludes yanked releases. A Security badge highlights a Security section, advisory ID or vulnerability term. Review the marked entries before upgrading.', 'The server checks every six hours by default. If a check fails, the last successful results stay visible. Check now reuses results for 30 seconds and never installs software. For air-gapped servers set WORMATION_UPDATE_CHECK_ENABLED=false or configure an internal WORMATION_UPDATE_CHECK_URL mirror.'] },
    { title: 'Check the installed release', steps: ['Open Admin settings → Installation → Changelog. Compare the version and short build revision with your deployment.', 'Find the Installed badge. Only that release and earlier versions are included. Yanked means the publisher withdrew a release.'] },
    { title: 'Find changes', paragraphs: ['Select a category or search by version, heading or change text. Select All and clear the search to restore the full history. If the installed version has no entry, earlier notes may still be available.'] },
  ],
} satisfies GuideArticle
