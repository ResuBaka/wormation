import type { GuideArticle } from '../topics'

export default {
  intro: 'Install and manage versioned WASM packages that add node types to the current tenant.',
  sections: [
    { title: 'Get a release bundle', paragraphs: ['On the publisher’s GitHub Releases page, download the .wormation-plugin asset for the exact version you want. Check its SHA-256 against the publisher’s job summary. For private repositories, ask the author for the bundle. If your installation requires signatures, request a signed build.'] },
    { title: 'Install a package', steps: ['Choose Upload package and select the .wormation-plugin bundle. Existing .rmplugin bundles also work.', 'Open Manage capabilities on the uploaded version. Review its requested permissions, select what it needs, and enable the version.'] },
    { title: 'Manage an installed version', paragraphs: ['Open Manage capabilities to update permissions or disable the version. Remove is available for disabled versions. Check any workflows that use the version before disabling or removing it.'] },
  ],
} satisfies GuideArticle
