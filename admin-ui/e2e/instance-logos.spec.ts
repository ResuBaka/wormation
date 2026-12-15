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

test('personal previews are reversible and override saved platform corners only in this browser', async ({ page, browser, baseURL }) => {
  await page.emulateMedia({ colorScheme: 'light' })
  await openAppearance(page)
  const root = page.locator('html')
  const dialog = page.getByRole('dialog', { name: 'Appearance' })
  const save = page.getByRole('button', { name: 'Save platform defaults' })
  const account = async () => {
    await page.getByRole('button', { name: 'Account menu' }).click()
    await page.getByRole('menuitem', { name: 'Appearance', exact: true }).click()
    await expect(dialog).toBeVisible()
  }
  const choose = async (label: string, name: string) => {
    await page.getByRole('combobox', { name: label, exact: true }).click()
    await page.getByRole('option', { name, exact: true }).click()
  }

  await expect(page.getByRole('combobox', { name: 'Default corner radius' })).toHaveText('0.375rem')
  await expect(root).toHaveCSS('--radius', '0.375rem')
  await choose('Default corner radius', '0.5rem')
  await expect(root).toHaveCSS('--radius', '0.5rem')
  await account()
  await choose('Dark scheme', 'Tokyo Night')
  await expect(root).toHaveAttribute('data-scheme', 'tokyo-night-night')
  await choose('Corner radius', 'Square (0rem)')
  await expect(dialog.getByRole('button', { name: 'Save changes' })).toHaveCSS('border-radius', '0px')
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(root).toHaveAttribute('data-scheme', 'default-light')
  await expect(root).toHaveCSS('--radius', '0.5rem')
  expect(await page.evaluate(() => localStorage.getItem('rustmation.appearance'))).toBeNull()
  await save.click()
  await expect(save).toBeDisabled()

  await account()
  await choose('Corner radius', 'Square (0rem)')
  await choose('Dark scheme', 'Tokyo Night')
  await dialog.getByRole('button', { name: 'Save changes' }).click()
  await expect(root).toHaveAttribute('data-scheme', 'default-light')
  await page.reload()
  await expect(save).toBeVisible()
  await expect(root).toHaveCSS('--radius', '0rem')
  await page.emulateMedia({ colorScheme: 'dark' })
  await expect(root).toHaveAttribute('data-scheme', 'tokyo-night-night')
  const visitor = await browser.newPage({ baseURL })
  try {
    await visitor.goto('/login')
    await expect(visitor.locator('html')).toHaveCSS('--radius', '0.5rem')
  } finally {
    await visitor.close()
  }
  await account()
  await dialog.getByRole('button', { name: 'Reset to defaults' }).click()
  await expect(root).toHaveAttribute('data-scheme', 'default-dark')
  await expect(root).toHaveCSS('--radius', '0.5rem')
  await dialog.getByRole('button', { name: 'Save changes' }).click()
  await expect(dialog).toHaveCount(0)
  expect(await page.evaluate(() => localStorage.getItem('rustmation.appearance'))).toBeNull()
  await account()
  await choose('Corner radius', 'Square (0rem)')
  await dialog.getByRole('button', { name: 'Save changes' }).click()
  await page.reload()
  await expect(root).toHaveCSS('--radius', '0rem')
  await account()
  await choose('Corner radius', 'Platform default (0.5rem)')
  await expect(root).toHaveCSS('--radius', '0.5rem')
  await expect(dialog.getByRole('combobox', { name: 'Corner radius' })).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(root).toHaveCSS('--radius', '0rem')
  await choose('Default corner radius', '0.375rem')
  await save.click()
  await expect(page.getByRole('button', { name: 'Discard changes' })).toHaveCount(0)
  await expect(root).toHaveCSS('--radius', '0rem')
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
