import { expect, test, type Page } from '@playwright/test'

async function stage(page: Page, mode: 'light' | 'dark') {
  const type = mode === 'light' ? 'png' : 'webp'
  const data = await page.evaluate(type => {
    const canvas = document.createElement('canvas')
    canvas.width = 120
    canvas.height = 30
    const ctx = canvas.getContext('2d')
    if (!ctx) throw Error('Missing canvas')
    ctx.fillStyle = type === 'png' ? 'black' : 'white'
    ctx.fillRect(0, 0, 120, 30)
    return canvas.toDataURL(`image/${type}`).split(',')[1] ?? ''
  }, type)
  const button = page.getByRole('button', { name: `Choose ${mode} logo` })
  const chooser = page.waitForEvent('filechooser')
  await button.click()
  await (await chooser).setFiles({ name: `logo.${type}`, mimeType: `image/${type}`, buffer: Buffer.from(data, 'base64') })
  const dialog = page.getByRole('dialog', { name: `Resize ${mode} logo` })
  await expect(dialog.locator('[data-scheme]')).toHaveAttribute('data-scheme', `default-${mode}`)
  if (mode === 'light') {
    await dialog.getByRole('spinbutton').fill('80')
    await expect(dialog).toContainText('80 × 20 px')
  }
  await dialog.getByRole('button', { name: 'Use this size' }).click()
  await expect(button).toBeFocused()
}

test('theme logos persist, switch on public pages and reset independently', async ({ page, browser, baseURL }) => {
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.goto('/admin/settings/appearance')
  await page.getByLabel('Email', { exact: true }).fill('smoke@example.test')
  await page.getByLabel('Password', { exact: true }).fill('browser-smoke-password')
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  const header = page.locator('header img').first()
  const save = page.getByRole('button', { name: 'Save logos' })
  await stage(page, 'light')
  await page.emulateMedia({ colorScheme: 'light' })
  await stage(page, 'dark')
  const surfaces = page.locator('fieldset [data-scheme]')
  await expect(surfaces).toHaveCount(2)
  const colors = await surfaces.evaluateAll(els => els.map(el => getComputedStyle(el).backgroundColor))
  expect(colors[0]).not.toBe(colors[1])
  await save.click()
  await expect(page.getByText('Custom dark logo')).toBeVisible()
  await page.reload()
  await expect(header).toHaveAttribute('src', /^data:image\/png/)
  await page.emulateMedia({ colorScheme: 'dark' })
  await expect(header).toHaveAttribute('src', /^data:image\/webp/)
  const visitor = await browser.newPage({ baseURL })
  try {
    for (const path of ['/login', '/invite']) {
      await visitor.emulateMedia({ colorScheme: 'light' })
      await visitor.goto(path)
      const logo = visitor.locator('main img').first()
      await expect(logo).toHaveAttribute('src', /^data:image\/png/)
      await visitor.emulateMedia({ colorScheme: 'dark' })
      await expect(logo).toHaveAttribute('src', /^data:image\/webp/)
      await visitor.reload()
      await expect(logo).toHaveAttribute('src', /^data:image\/webp/)
    }
  } finally {
    await visitor.close()
  }
  await page.getByRole('button', { name: 'Reset dark logo' }).click()
  await expect(header).toHaveAttribute('src', /wormation-icon/)
  await expect(page.getByText('Custom light logo')).toBeVisible()
  await stage(page, 'dark')
  await save.click()
  await expect(page.getByText('Custom dark logo')).toBeVisible()
  await page.getByRole('button', { name: 'Reset light logo' }).click()
  await expect(page.getByText('Using default logo')).toBeVisible()
  await page.emulateMedia({ colorScheme: 'light' })
  await expect(header).toHaveAttribute('src', /wormation-icon/)
  await expect(page.getByText('Custom dark logo')).toBeVisible()
  await page.getByRole('button', { name: 'Reset all to default' }).click()
  await expect(header).toHaveAttribute('src', /wormation-icon/)
  await expect(page.getByText('Using default logo')).toHaveCount(2)
  expect(await surfaces.evaluateAll(els => els.map(el => getComputedStyle(el).backgroundColor))).toEqual(colors)
})
