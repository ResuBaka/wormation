import type { GuideArticle } from '../topics'

export default {
  intro: 'Install and manage versioned WASM packages that add node types to the current tenant.',
  sections: [
    { title: 'Find a public release', steps: ['Choose Marketplace and search GitHub using words, not search qualifiers. Authors add the wormation-plugin topic themselves. Check the linked repository before trusting the publisher.', 'Open Versions. The highest stable version is recommended. Select Include prereleases to see test builds. If GitHub limits requests, wait for the displayed retry time.'] },
    { title: 'Register a Git repository', steps: ['In Private sources, choose Add Git source. Enter a name, HTTPS clone URL and package ID. For authenticated access, select a read-only HTTP Basic credential with exactly the same origin. Choose Test access, then Save source.', 'Choose Refresh versions to find tagged dist/plugin.wormation-plugin files. Rotate credential or Remove source invalidates pending previews. Register a new source to change the URL. Installed versions keep working.'] },
    { title: 'Review and upgrade', steps: ['Choose Preview on the exact tag. Check the repository, commit, signature, hashes, exports and requested permissions. Compare with installed versions. A different repository requires explicit acceptance.', 'Choose Install version within 15 minutes. Open Manage capabilities and enable only the grants you need. Check for updates checks the same source. Test a replacement in a draft and publish it. To roll back, select the retained version in the draft and publish again.'] },
    { title: 'Get a release bundle', paragraphs: ['On the publisher’s GitHub Releases page, download the .wormation-plugin asset for the exact version you want. Check its SHA-256 against the publisher’s job summary. For private repositories, ask the author for the bundle. If your installation requires signatures, request a signed build.'] },
    { title: 'Install a package', steps: ['Choose Upload package and select the .wormation-plugin bundle. Existing .rmplugin bundles also work.', 'Open Manage capabilities on the uploaded version. Review its requested permissions, select what it needs, and enable the version.'] },
    { title: 'Manage an installed version', paragraphs: ['Open Manage capabilities to update permissions or disable the version. Remove is available for disabled versions. Check any workflows that use the version before disabling or removing it.'] },
  ],
} satisfies GuideArticle
