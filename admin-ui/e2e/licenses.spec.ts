import { expect, test } from '@playwright/test'

test('public notices include both icon licenses and contextual help', async ({ page }) => {
  await page.goto('/login')
  await page.getByRole('link', { name: 'Open-source licenses' }).click()
  await page.getByLabel('Component scope').selectOption('asset')
  await page.getByLabel('License SPDX').selectOption('ISC AND MIT')
  await page.getByRole('searchbox').fill('Cole Bemis')
  await page.locator('summary').filter({ hasText: 'Feather Icons' }).click()
  await expect(page.locator('details[open] pre')).toContainText('2013-present Cole Bemis')
  await expect(page.locator('details[open] pre')).toContainText('derived from the Feather project')
  await page.getByRole('link', { name: 'Help' }).click()
  await expect(page.getByRole('dialog')).toContainText('Find a notice')
})
