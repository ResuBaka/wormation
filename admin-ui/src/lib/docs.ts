/** Public documentation site; `latest` always points at the newest release. */
export const DOCS_BASE = 'https://docs.wormation.com/wormation/latest'

/** Link to a page of the public docs, e.g. `docsUrl('ai-agents')`. */
export function docsUrl(page: string): string {
  return `${DOCS_BASE}/${page}.html`
}
