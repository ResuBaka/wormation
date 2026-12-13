import type { GuideArticle } from '../topics'

export default {
  intro: 'Connect OpenBao or HashiCorp Vault once per tenant. Workers retrieve the current value directly from KV v2.',
  sections: [{ title: 'Connect a manager', steps: [
    'Select Add secret manager. Enter an HTTPS server URL and a scoped token or reusable AppRole login. Adjust the mounts under Advanced.',
    'Test connection checks authentication. If token lookup is denied, expand Check a known secret and enter a relative path and key before testing again.',
    'Save, then test the saved connection to record its status. For private servers, ask your operator to allow the exact origin on all workers.',
  ] }, { title: 'Use or remove a key', paragraphs: [
    'Select Secret manager in a credential or OAuth app. Choose an existing label or enter a path such as orders/api and key such as token. Check & use confirms access without revealing the value. Saving publishes the reference to tenant admins.',
    'Rebind consumers before removing a reference. Remove all references before deleting the manager. Neither action deletes vault data.',
  ] }],
} satisfies GuideArticle
