// Only the trusted viewer controls may turn these indices into blob URLs.
// Neither the sanitized article nor its event handlers can grant permission.
export function deferRemoteImages(fragment: DocumentFragment): string[] {
  const images: string[] = []
  for (const image of fragment.querySelectorAll('img')) {
    image.removeAttribute('data-external-image')
    const src = image.getAttribute('src')?.trim()
    if (!src) continue
    image.removeAttribute('src')
    try {
      const url = new URL(src, 'https://asset.localhost/')
      if (url.username || url.password) continue
      if (['data:', 'blob:', 'asset:'].includes(url.protocol) ||
        ['http://asset.localhost', 'https://asset.localhost'].includes(url.origin)) {
        image.setAttribute('src', src)
      } else if (url.protocol === 'https:') {
        image.dataset.externalImage = String(images.length)
        image.title = url.host + url.pathname
        image.alt = image.alt || url.host
        images.push(url.href)
      }
    } catch { /* Keep only the alt text for invalid sources. */ }
  }
  return images
}
