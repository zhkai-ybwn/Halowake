// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import ImageControls from '@/components/RemoteImageControls.vue'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '@/i18n'
import { fetchMock, setFetchHandler } from '@/test/setup'
import { renderSkillMarkdownPreview } from '../skills/skill-markdown-preview'
import { renderMarkdown } from '../markdown/markdown-service'

describe('on-demand Markdown rendering', () => {
  it('highlights common languages and safely falls back for an unknown language', () => {
    const highlighted = renderMarkdown('```typescript\nconst answer: number = 42\n```').html
    expect(highlighted).toContain('hljs-keyword')
    const fallback = renderMarkdown('```not-a-registered-language\n<script>alert(1)</script>\n```').html
    expect(fallback).toContain('&lt;script&gt;')
    expect(fallback).not.toContain('<script>')
  })

  it('preserves supported Markdown, Mermaid, math and SVG content after the dependency update', async () => {
    const { html, toc } = renderMarkdown([
      '# Orchard', '[Docs](https://example.invalid/docs)', '![demo](https://example.invalid/image.png)',
      '```ts', 'const sample = 1', '```', '```mermaid', 'graph TD', 'A-->B', '```',
      '<svg width="10" height="10"><circle cx="4" cy="4" r="2" /></svg>', '<form>not a form</form>',
    ].join('\n'))
    expect(toc[0]?.text).toBe('Orchard')
    for (const part of ['https://example.invalid/docs', 'image.png', 'hljs', 'md-mermaid-raw', '<circle']) {
      expect(html).toContain(part)
    }
    expect(html).not.toContain('<form')
    const { default: mermaid } = await import('mermaid')
    expect(await mermaid.parse('graph TD\nA-->B')).toBeTruthy()
    const moduleApi = 'node:module'
    const { createRequire } = await import(moduleApi)
    const resolveHere = createRequire(import.meta.url)
    const katex = createRequire(resolveHere.resolve('mermaid'))('katex')
    expect(katex.renderToString('x^2 + 1')).toContain('katex-html')
  })
})

describe('document image permissions', () => {
  it('keeps local images but never publishes remote sources, including raw HTML, srcset and SVG', () => {
    const result = renderMarkdown([
      '![photo](https://img.example.invalid/one.png)',
      '![local](data:image/png;base64,AAAA)',
      '<img src="//cdn.example.invalid/two.png" srcset="https://img.example.invalid/x 2x">',
      '<svg><image href="https://img.example.invalid/x" /></svg>',
      '<video poster="https://img.example.invalid/y"></video>',
      '<img src="http://plain.invalid/three"><img src="https://u:p@img.example.invalid/secret">',
    ].join('\n\n'))
    const article = document.createElement('article')
    article.innerHTML = result.html
    article.dispatchEvent(new Event('scroll'))
    expect(article.querySelectorAll('[src], [srcset], [poster], image')).toHaveLength(1)
    expect(article.querySelector('[src]')?.getAttribute('src')).toBe('data:image/png;base64,AAAA')
    expect(result.remoteImages).toEqual(['https://img.example.invalid/one.png', 'https://cdn.example.invalid/two.png'])
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('applies the same opt-in to approved skill image hosts only', () => {
    const preview = renderSkillMarkdownPreview({
      kind: 'README', path: 'README.md', url: 'https://github.com/demo/repo/blob/HEAD/README.md',
      text: '![allowed](img.png) ![blocked](https://other.invalid/x.png)',
    })
    expect(preview.html).not.toContain('src=')
    expect(preview.remoteImages).toEqual(['https://raw.githubusercontent.com/demo/repo/HEAD/img.png'])
  })

  it('loads only an approved origin without credentials and cancels access on revoke and document switch', async () => {
    const doc = renderMarkdown('![one](https://a.invalid/test.png) ![two](https://b.invalid/test.png)')
    const article = document.createElement('article')
    article.innerHTML = doc.html
    const signals: AbortSignal[] = []
    setFetchHandler(async (_url, init) => {
      signals.push(init!.signal as AbortSignal)
      return new Response('image', { headers: { 'Content-Type': 'image/png' } })
    })
    const create = vi.fn(() => 'blob:doc')
    const revoke = vi.fn()
    vi.stubGlobal('URL', class extends URL { static createObjectURL = create; static revokeObjectURL = revoke })
    const wrapper = mount(ImageControls, { props: { images: doc.remoteImages, target: article }, global: { plugins: [i18n] } })
    try {
      expect(fetchMock).not.toHaveBeenCalled()
      await wrapper.get('button').trigger('click')
      await flushPromises()
      expect(fetchMock).toHaveBeenCalledExactlyOnceWith('https://a.invalid/test.png', expect.objectContaining({
        credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'error',
      }))
      expect(article.querySelector('img')?.getAttribute('src')).toBe('blob:doc')
      await wrapper.get('button').trigger('click')
      expect(signals[0].aborted).toBe(true)
      expect(revoke).toHaveBeenCalledWith('blob:doc')
      expect(article.querySelector('[src]')).toBeNull()
      await wrapper.get('button').trigger('click')
      await wrapper.setProps({ images: [...doc.remoteImages] })
      await flushPromises()
      expect(signals[1].aborted).toBe(true)
      expect(article.querySelector('[src]')).toBeNull()
      expect(fetchMock).toHaveBeenCalledTimes(2)
    } finally { wrapper.unmount(); vi.unstubAllGlobals() }
  })
})

it('uses escaped plain text for large documents and leaves oversized code unhighlighted', () => {
  const content = '<img src="https://example.invalid/test">' + 'x'.repeat(300_000)
  const result = renderMarkdown(content)
  expect(result.html).toContain('&lt;img')
  expect(result.remoteImages).toEqual([])
  expect(result.html).toContain('md-large-plain')
  const block = renderMarkdown('```js\n' + 'const a = 1\n'.repeat(4000) + '\n```')
  expect(block.html).not.toContain('hljs-keyword')
})
