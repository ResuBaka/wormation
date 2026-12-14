import { readFileSync } from 'node:fs'

import { expect, test } from '@playwright/test'

const version = readFileSync('../Cargo.toml', 'utf8').match(/^version = "([^"]+)"/m)?.[1]
for (const width of [1440, 390]) {
  test(`installation release history at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 })
    await page.goto('/admin/settings/system')
    await page.getByLabel('Email', { exact: true }).fill('smoke@example.test')
    await page.getByLabel('Password', { exact: true }).fill('browser-smoke-password')
    await page.getByRole('button', { name: 'Sign in', exact: true }).click()
    if (width < 768) await page.getByRole('button', { name: 'Open admin settings navigation' }).click()
    await page.getByRole('link', { name: 'Changelog' }).click()
    const current = page.getByRole('article').first()
    await expect(current).toContainText(`v${version}`)
    await expect(current).toContainText('Installed')
    await page.getByRole('searchbox').fill(`v${version}`)
    await expect(page.getByRole('article')).toHaveCount(1)
    await page.getByRole('link', { name: 'Help' }).click()
    await expect(page.getByRole('dialog')).toContainText('Check the installed release')
  })
}
