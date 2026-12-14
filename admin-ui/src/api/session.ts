const CSRF_COOKIE = '__Host-rustmation-csrf'

let listener: (() => void) | undefined
let selectionListener: (() => void) | undefined

export function onTenantSelectionRequired(fn: () => void) {
  selectionListener = fn
}

export function tenantSelectionRequired() {
  selectionListener?.()
}

export function safeDestination(path: unknown): string {
  if (typeof path !== 'string' || !path.startsWith('/') || path.startsWith('//')
    || /[\\\r\n\t]/.test(path)) return '/flows'
  const url = new URL(path, location.origin)
  if (url.pathname.startsWith('//') || ['/select-tenant', '/login'].includes(url.pathname)) return '/flows'
  return url.pathname + url.search + url.hash
}

export function csrfToken(): string | undefined {
  const prefix = `${CSRF_COOKIE}=`
  return document.cookie.split(';').map((entry) => entry.trim())
    .find((entry) => entry.startsWith(prefix))?.slice(prefix.length)
}

export function clearSession() {
  document.cookie = `${CSRF_COOKIE}=; Path=/; Max-Age=0; Secure; SameSite=Lax`
  localStorage.removeItem('rustmation.token')
}

/** Called when the server rejects the session. */
export function onSessionExpired(fn: () => void) {
  listener = fn
}

export function sessionExpired() {
  clearSession()
  listener?.()
}
