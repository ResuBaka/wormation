import { toast } from 'vue-sonner'

export function warnDevelopmentLinks(json: string) {
  if (/"type"\s*:\s*"devlink\./.test(json)) {
    toast.warning('This export uses development plugins. Link the same projects on the destination before importing.')
  }
}

export function downloadJson(json: string, filename: string): void {
  warnDevelopmentLinks(json)
  const url = URL.createObjectURL(new Blob([json], { type: 'application/json' }))
  const link = document.createElement('a')
  link.href = url
  link.download = filename
  link.click()
  URL.revokeObjectURL(url)
}
