import type { GuideArticle } from '../topics'

export default {
  intro: 'Owners and administrators can change how the active tenant appears in tenant lists and menus.',
  sections: [
    { title: 'Identify the workspace', steps: ['Check the read-only slug. Edit the name and add a description of up to 500 characters.', 'Enter up to eight comma-separated tags of 1–32 characters each. Use letters a–z, digits, spaces, dots, underscores or hyphens. Tags are lowercased and duplicates removed.', 'Choose an icon or emoji and select Save details.'] },
    { title: 'Use a logo', steps: ['Select Choose logo and open a PNG, JPEG or WebP up to 20 MiB. Adjust its longest side to fit within 1024 × 1024 pixels and 512 KiB.', 'Select Use this size, then Save logo. The logo replaces the icon in tenant lists. Select Reset to icon fallback to show the icon again.'] },
  ],
} satisfies GuideArticle
