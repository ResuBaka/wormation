import { inject, onScopeDispose, provide, shallowRef, type InjectionKey, type ShallowRef } from 'vue'

export interface QuickAction {
  id: string
  label: string
  available: () => boolean
  run: () => void | Promise<void>
}

interface PageActions {
  label: string
  actions: readonly QuickAction[]
}

const key: InjectionKey<ShallowRef<PageActions | undefined>> = Symbol('quick actions')

export function provideQuickActions(): void {
  provide(key, shallowRef<PageActions>())
}

export function useQuickActions() {
  return inject(key, undefined)
}

export function registerQuickActions(label: string, actions: readonly QuickAction[]): void {
  const current = useQuickActions()
  if (!current) return
  const page = { label, actions }
  current.value = page
  onScopeDispose(() => {
    if (current.value === page) current.value = undefined
  })
}
