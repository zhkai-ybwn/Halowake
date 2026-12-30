import { onScopeDispose, watch, type Ref } from 'vue'
import { usePreferencesStore } from '@/stores/preferences'

function escapeHtml(str: string) {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

export function useMarkdownDiagrams(articleContent: Ref<HTMLElement | null>) {
  const preferencesStore = usePreferencesStore()
  let generation = 0

  // 切换文档、主题或卸载时，已提交给 Mermaid 的任务可能仍在执行。
  function invalidateDiagrams() {
    generation++
  }

  onScopeDispose(invalidateDiagrams)
  watch(
    () => preferencesStore.resolvedTheme,
    () => {
      void renderMermaidDiagrams()
    }
  )

  async function renderMermaidDiagrams() {
    const request = ++generation
    const root = articleContent.value
    if (!root) return
    const isCurrent = (node: Node) =>
      request === generation && articleContent.value === root && root.contains(node)
    const containers = root.querySelectorAll<HTMLElement>('.md-mermaid-container')
    if (!containers.length) return

    const { default: mermaid } = await import('mermaid')
    if (!containers[0] || !isCurrent(containers[0])) return

    const isDark =
      preferencesStore.resolvedTheme === 'dark' ||
      document.documentElement.getAttribute('data-theme') === 'dark'

    mermaid.initialize({
      startOnLoad: false,
      theme: isDark ? 'dark' : 'default',
      themeVariables: isDark
        ? {
            darkMode: true,
            background: 'transparent',
            mainBkg: '#2c2c2e',
            nodeBorder: '#4fa397',
            clusterBkg: '#1c1c1e',
            clusterBorder: '#38383a',
            lineColor: '#8e8e93',
            fontFamily: 'system-ui, -apple-system, sans-serif',
            fontSize: '13px',
          }
        : {
            darkMode: false,
            background: 'transparent',
            mainBkg: '#ffffff',
            nodeBorder: '#39786f',
            clusterBkg: '#f5f5f7',
            clusterBorder: '#d1d1d6',
            lineColor: '#636366',
            fontFamily: 'system-ui, -apple-system, sans-serif',
            fontSize: '13px',
          },
      securityLevel: 'strict',
      // Mermaid otherwise renders its own error SVG in a temporary document.body node.
      // In Mermaid 11 that node is not removed after a parse failure, so it leaks into
      // every routed page. We already render a scoped error state in the chart card.
      suppressErrorRendering: true,
    })

    let index = 0
    for (const container of Array.from(containers)) {
      const rawEl = container.querySelector('.md-mermaid-raw')
      const viewport = container.querySelector<HTMLElement>('.md-mermaid-viewport')
      if (!rawEl || !viewport) continue

      const encoded = rawEl.getAttribute('data-source') || ''
      const code = decodeURIComponent(encoded).trim()
      if (!code) continue

      index++
      const renderId = `mermaid-svg-${Date.now()}-${index}`

      try {
        const { svg } = await mermaid.render(renderId, code)
        if (!isCurrent(viewport)) return
        viewport.innerHTML = svg
      } catch (err: unknown) {
        if (!isCurrent(viewport)) return
        console.warn('Mermaid render error:', err)
        const errorMsg = err instanceof Error ? err.message : String(err)
        viewport.innerHTML = `<div class="md-mermaid-error">
          <span class="error-badge">流程图语法提示</span>
          <span class="error-msg">${escapeHtml(errorMsg || '图表语法有误，已切换为代码视图')}</span>
        </div>`
        const codeEl = container.querySelector<HTMLElement>('.md-mermaid-code')
        if (codeEl) codeEl.hidden = false
        const toggleBtn = container.querySelector<HTMLElement>(
          '.md-mermaid-view-toggle .view-toggle-text'
        )
        if (toggleBtn) toggleBtn.textContent = '隐藏代码'
      }
    }
  }

  return { renderMermaidDiagrams, invalidateDiagrams }
}
