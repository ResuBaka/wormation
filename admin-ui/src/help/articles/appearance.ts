import type { GuideArticle } from '../topics'

export default {
  intro: 'Set the default theme and branding for this installation. This page requires installation administrator access.',
  sections: [
    {
      title: 'Change the installation logo',
      steps: [
        'Under Instance logos, select Choose light logo or Choose dark logo. Pick a PNG, JPEG, or WebP file up to 20 MiB.',
        'Switch between Header and Sign-in and invitations to check each logo at its displayed size. Wormation automatically resizes the full image without cropping to fit within 1024 × 1024 pixels and 512 KiB.',
        'Select Save logos to update the header, sign-in page and invitations. Each mode uses only its own upload. A mode without an upload shows the built-in Wormation artwork. If one upload fails, retry the staged logo or select Discard.',
        'Select Reset light logo or Reset dark logo to remove one variant, or Reset all to default to restore the Wormation artwork. Your color schemes stay the same.',
      ],
    },
    {
      title: 'Set the default theme',
      paragraphs: [
        'Choose a Default light scheme or Default dark scheme to preview it in this tab. The logo previews show both selected schemes.',
        'Choose Default corner radius to preview square or rounded corners on controls in both modes. The starting radius is 0.125rem.',
        'Select Save platform defaults to apply the schemes and radius. Select Discard changes or leave the page to cancel the preview. Your browser preferences stay the same.',
        'For a theme that only affects your browser, use Appearance in the account menu.',
        'Select Wormatia in both lists to use the club’s red palette in light and dark mode.',
      ],
    },
  ],
} satisfies GuideArticle
