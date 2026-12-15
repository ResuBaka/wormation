import { expect, test } from '@playwright/test'

test('create an account on a provider without installing a node', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 600 })
  await page.goto('/plugins')
  await page.getByLabel('Email', { exact: true }).fill('smoke@example.test')
  await page.getByLabel('Password', { exact: true }).fill('browser-smoke-password')
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Upload package' })).toBeVisible()
  const manifest = {
    id: 'standalone-shop', version: '1.0.0', credential_provider: true, kinds: [],
    hosts_from_credentials: true,
    credential_types: Array.from({ length: 8 }, (_, index) => ({
      id: `shop${index}`, label: index ? `Shop account ${index}` : 'Standalone shop token',
      fields: [{ name: 'token', label: 'Shop token', secret: true }],
      auth: { kind: 'bearer', token: 'token' },
    })),
  }
  await page.locator('input[type=file]').setInputFiles({
    name: 'standalone-shop.wormation-plugin', mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ manifest, component: '' })),
  })
  const dialog = page.getByRole('dialog')
  const save = dialog.getByRole('button', { name: 'Save approvals' })
  await expect(save).toBeInViewport({ ratio: 1 })
  await dialog.getByRole('checkbox', { name: /Standalone shop token/ }).check()
  await dialog.getByRole('checkbox', { name: /Shop account 7/ }).scrollIntoViewIfNeeded()
  await expect(save).toBeInViewport({ ratio: 1 })
  await save.click()
  await expect(page.getByText('1 of 8 types approved.', { exact: false })).toBeVisible()
  await page.getByRole('link', { name: 'Manage credentials', exact: true }).click()
  await page.getByRole('button', { name: 'New credential' }).click()
  await dialog.getByLabel('Name', { exact: true }).fill('Standalone shop sandbox')
  await dialog.locator('#credential-editor-type').click()
  await page.getByRole('option', { name: /Standalone shop token · Provider: standalone-shop/ }).click()
  await dialog.getByLabel(/Service URL/).fill('https://shop.example.com')
  await dialog.locator('#credential-token').fill('fixture-token')
  await dialog.getByRole('button', { name: 'Save credential' }).click()
  await expect(dialog).toBeHidden()
  await expect(page.getByText(/Standalone shop token · Provider: standalone-shop/).first()).toBeVisible()
})
