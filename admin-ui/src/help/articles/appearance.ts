import type { GuideArticle } from '../topics'

export default {
  intro: 'Set the default theme and branding for this installation. This page requires installation administrator access.',
  sections: [
    {
      title: 'Build a custom color scheme',
      steps: [
        'Select New color scheme, choose Light or Dark and start from a preset. Use Duplicate to adapt an existing scheme, or Import JSON to load a file saved with Export JSON.',
        'Enter a name and adjust the colors. Check the preview and WCAG AA ratios. Warnings do not prevent saving. Preview on whole app is temporary.',
        'If the active tenant has enabled the Flow assistant, Generate with AI sends your prompt, mode and optionally the current colors to its provider. Review the draft before saving.',
        'Select Save scheme to make it publicly available across the installation. Choose it in a default selector and save platform defaults, or select it for just this browser under Appearance.',
        'You can save up to 50 schemes. Deleting a platform default restores Default for that mode. Browsers using a deleted scheme follow the platform setting.',
      ],
    },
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
        'Choose Default corner radius to preview square or rounded corners on controls in both modes. The starting radius is 0.375rem.',
        'Select Save platform defaults to apply the schemes and radius. Select Discard changes or leave the page to cancel the preview. Your browser preferences stay the same.',
        'For a theme that only affects your browser, use Appearance in the account menu.',
        'Select Wormatia in both lists to use the club’s red palette in light and dark mode.',
      ],
    },
  ],
} satisfies GuideArticle
