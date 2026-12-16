import { useConfirm } from '@/composables/useConfirm'

export function confirmTenantReferences(document: unknown) {
  const pending = [document]
  while (pending.length) {
    const node = pending.pop()
    if (!node || typeof node !== 'object') continue
    if ('type' in node && node.type === 'core.variable' && 'config' in node && node.config
      && typeof node.config === 'object' && 'scope' in node.config && node.config.scope === 'tenant') {
      return useConfirm()({
        title: 'Import shared variable references?',
        message: 'These workflows will read or change existing names in the destination tenant. Stored values are not copied.',
        confirmLabel: 'Import',
      })
    }
    for (const child of Object.values(node)) pending.push(child)
  }
  return true
}
