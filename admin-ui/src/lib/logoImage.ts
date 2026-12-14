export const maxLogoBytes = 512 * 1024
export const maxLogoEdge = 1024

export async function resizeLogo(image: CanvasImageSource, width: number, height: number) {
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const context = canvas.getContext('2d')
  if (!context) throw Error('Canvas is unavailable')
  context.imageSmoothingQuality = 'high'
  context.drawImage(image, 0, 0, width, height)

  // Prefer lossless artwork, then try WebP to retain transparency at a smaller size.
  const png = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, 'image/png'))
  if (png && png.size <= maxLogoBytes) return png
  const webp = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, 'image/webp', 0.75))
  if (!webp) throw Error('Image encoding failed')
  return webp
}

export async function prepareInstanceLogo(file: File): Promise<Blob> {
  const image = await createImageBitmap(file)
  try {
    const longest = Math.max(image.width, image.height)
    if (longest <= maxLogoEdge && file.size <= maxLogoBytes) return file
    // Always draw from the original, including when a detailed image needs another pass.
    for (let edge = Math.min(longest, maxLogoEdge); edge > 0; edge = Math.floor(edge * 0.75)) {
      const scale = edge / longest
      const logo = await resizeLogo(image, Math.max(1, Math.round(image.width * scale)), Math.max(1, Math.round(image.height * scale)))
      if (logo.size <= maxLogoBytes) return logo
    }
    throw Error('Image exceeds the logo size limit')
  } finally {
    image.close()
  }
}
