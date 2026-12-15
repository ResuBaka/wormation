import { nodeIcon } from '@/lib/icons'

export const forgeProviders = [
  { value: 'forgejo', label: 'Forgejo', type: 'forgejoApi', defaultUrl: '' },
  { value: 'gitlab', label: 'GitLab', type: 'gitlabApi', defaultUrl: 'https://gitlab.com' },
  { value: 'github', label: 'GitHub.com', type: 'githubApi', defaultUrl: 'https://api.github.com' },
]
export function forgeIcon(type: string) {
  const provider = forgeProviders.find(p => p.type === type)
  return provider && nodeIcon(`brand:${provider.value}`)
}

export function forgeDefaults(type: string, baseUrl?: string): Record<string, string> {
  const provider = forgeProviders.find(p => p.type === type)
  return provider ? { baseUrl: baseUrl || provider.defaultUrl } : {}
}
