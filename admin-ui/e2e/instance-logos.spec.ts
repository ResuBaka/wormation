import { expect, test, type Locator, type Page } from '@playwright/test'

async function size(image: Locator) {
  return image.evaluate(async el => {
    if (!(el instanceof HTMLImageElement)) throw Error('Expected logo image')
    await el.decode()
    const { width, height } = el.getBoundingClientRect()
    return { width, height }
  })
}

async function stage(page: Page, mode: 'light' | 'dark') {
  const type = mode === 'light' ? 'png' : 'webp'
  const data = await page.evaluate(type => {
    const canvas = document.createElement('canvas')
    canvas.width = type === 'png' ? 2048 : 120
    canvas.height = canvas.width / 4
    const ctx = canvas.getContext('2d')
    if (!ctx) throw Error('Missing canvas')
    ctx.fillStyle = type === 'png' ? 'black' : 'white'
    ctx.fillRect(0, 0, canvas.width, canvas.height)
    return canvas.toDataURL(`image/${type}`).split(',')[1] ?? ''
  }, type)
  const button = page.getByRole('button', { name: `Choose ${mode} logo` })
  const chooser = page.waitForEvent('filechooser')
  await button.click()
  await (await chooser).setFiles({ name: `logo.${type}`, mimeType: `image/${type}`, buffer: Buffer.from(data, 'base64') })
  const preview = page.getByAltText(`Selected ${mode} logo preview`)
  await expect(preview).toHaveJSProperty('naturalWidth', mode === 'light' ? 1024 : 120)
  await expect(preview).toHaveJSProperty('naturalHeight', mode === 'light' ? 256 : 30)
  await expect(page.getByRole('dialog')).toHaveCount(0)
}

async function openAppearance(page: Page) {
  await page.goto('/admin/settings/appearance')
  await page.getByLabel('Email', { exact: true }).fill('smoke@example.test')
  await page.getByLabel('Password', { exact: true }).fill('browser-smoke-password')
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
}

test('platform scheme previews are temporary and respect personal settings on exit', async ({ page }) => {
  const preferences = JSON.stringify({ mode: 'light', lightScheme: 'solarized-light' })
  await page.addInitScript(value => localStorage.setItem('rustmation.appearance', value), preferences)
  await openAppearance(page)
  const root = page.locator('html')
  const save = page.getByRole('button', { name: 'Save platform defaults' })
  const choose = async (mode: string, name: string) => {
    await page.getByRole('combobox', { name: `Default ${mode} scheme` }).click()
    await page.getByRole('option', { name, exact: true }).click()
  }
  await expect(root).toHaveAttribute('data-scheme', 'solarized-light')
  await choose('light', 'Tokyo Day')
  await expect(root).toHaveAttribute('data-scheme', 'tokyo-night-day')
  await choose('dark', 'Tokyo Night')
  await expect(root).toHaveAttribute('data-scheme', 'tokyo-night-night')
  await expect(root).toHaveClass(/\bdark\b/)
  const logos = page.locator('fieldset [data-scheme]')
  await expect(logos.first()).toHaveAttribute('data-scheme', 'tokyo-night-day')
  await expect(logos.last()).toHaveAttribute('data-scheme', 'tokyo-night-night')
  expect(await page.evaluate(() => localStorage.getItem('rustmation.appearance'))).toBe(preferences)
  await page.getByRole('button', { name: 'Discard changes' }).click()
  await expect(root).toHaveAttribute('data-scheme', 'solarized-light')
  await expect(save).toBeDisabled()
  await choose('dark', 'Tokyo Night')
  await page.getByRole('link', { name: 'Tenants', exact: true }).click()
  await expect(root).toHaveAttribute('data-scheme', 'solarized-light')
  await page.getByRole('link', { name: 'Platform appearance' }).click()
  await expect(logos.last()).toHaveAttribute('data-scheme', 'default-dark')
  await choose('dark', 'Tokyo Night')
  await save.click()
  await expect(root).toHaveAttribute('data-scheme', 'solarized-light')
  await expect(logos.last()).toHaveAttribute('data-scheme', 'tokyo-night-night')
  await choose('dark', 'Default')
  await save.click()
  await expect(page.getByRole('button', { name: 'Discard changes' })).toHaveCount(0)
})

test('theme logos persist, switch on public pages and reset independently', async ({ page, browser, baseURL }) => {
  await page.emulateMedia({ colorScheme: 'dark' })
  await openAppearance(page)
  const header = page.locator('header img').first()
  const save = page.getByRole('button', { name: 'Save logos' })
  await stage(page, 'light')
  await page.emulateMedia({ colorScheme: 'light' })
  await stage(page, 'dark')
  const surfaces = page.locator('fieldset [data-scheme]')
  await expect(surfaces).toHaveCount(2)
  const colors = await surfaces.evaluateAll(els => els.map(el => getComputedStyle(el).backgroundColor))
  expect(colors[0]).not.toBe(colors[1])
  const light = surfaces.first().locator('img')
  const dark = surfaces.last().locator('img')
  const headerSizes = [await size(light), await size(dark)]
  await page.getByText('Sign-in and invitations', { exact: true }).click()
  const publicSizes = [await size(light), await size(dark)]
  expect(publicSizes).not.toEqual(headerSizes)
  await save.click()
  await expect(page.getByText('Custom dark logo')).toBeVisible()
  expect([await size(light), await size(dark)]).toEqual(publicSizes)
  await page.reload()
  await expect(header).toHaveAttribute('src', /^data:image\/png/)
  expect([await size(light), await size(dark)]).toEqual(headerSizes)
  expect(await size(header)).toEqual(headerSizes[0])
  await page.emulateMedia({ colorScheme: 'dark' })
  await expect(header).toHaveAttribute('src', /^data:image\/webp/)
  expect(await size(header)).toEqual(headerSizes[1])
  const visitor = await browser.newPage({ baseURL })
  try {
    for (const path of ['/login', '/invite']) {
      await visitor.emulateMedia({ colorScheme: 'light' })
      await visitor.goto(path)
      const logo = visitor.locator('main img').first()
      await expect(logo).toHaveAttribute('src', /^data:image\/png/)
      expect(await size(logo)).toEqual(publicSizes[0])
      await visitor.emulateMedia({ colorScheme: 'dark' })
      await expect(logo).toHaveAttribute('src', /^data:image\/webp/)
      expect(await size(logo)).toEqual(publicSizes[1])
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
