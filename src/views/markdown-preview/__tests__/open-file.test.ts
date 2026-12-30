import { flushPromises, shallowMount } from '@vue/test-utils'
import { NDropdown } from 'naive-ui'
import { createPinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { useMarkdownHistoryStore } from '@/stores/markdown-history'
import { invokeMock, setTauriInvokeHandler } from '@/test/setup'
import { usePreferencesStore } from '@/stores/preferences'
import MarkdownDocumentViewer from '../components/MarkdownDocumentViewer.vue'
import MarkdownPreviewView from '../MarkdownPreviewView.vue'

const { showError, renderDiagram } = vi.hoisted(() => ({ showError: vi.fn(), renderDiagram: vi.fn() }))
vi.mock('mermaid', () => ({ default: { initialize: vi.fn(), render: renderDiagram } }))
vi.mock('naive-ui', async importOriginal => ({
  ...await importOriginal<typeof import('naive-ui')>(),
  useMessage: () => ({ error: showError, success: vi.fn() }),
}))
vi.mock('@/composables/useVisiblePolling', () => ({ useVisiblePolling: vi.fn() }))

function fileInfo(path: string, name: string) {
  return { path, name, content: `# ${name}`, size: name.length + 2, modifiedAt: 1 }
}

async function mountPreview(file?: string) {
  const pinia = createPinia()
  const history = useMarkdownHistoryStore(pinia)
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/markdown', name: 'markdown-preview', component: MarkdownPreviewView }],
  })
  await router.push({ name: 'markdown-preview', query: { file } })
  const wrapper = shallowMount(MarkdownPreviewView, { global: { plugins: [pinia, router, i18n] } })
  return { wrapper, router, history }
}

it('reads a recent file once through the preview route', async () => {
  const file = fileInfo('/notes/recent.md', 'recent.md')
  let finishRead!: (value: typeof file) => void
  const pendingRead = new Promise<typeof file>(resolve => { finishRead = resolve })
  setTauriInvokeHandler(() => pendingRead)
  const { wrapper, router, history } = await mountPreview()
  try {
    history.addRecentFile(file.path, file.name)
    await wrapper.vm.$nextTick()
    const menu = wrapper.getComponent(NDropdown)
    const option = { key: file.path, label: file.name }
    menu.vm.$emit('select', file.path, option)
    await flushPromises()
    expect(router.currentRoute.value.query.file).toBe(file.path)

    menu.vm.$emit('select', file.path, option)
    finishRead(file)
    await flushPromises()
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'read_markdown_file')).toEqual([
      ['read_markdown_file', { filePath: file.path }],
    ])
    expect(wrapper.get('.md-file-name').text()).toBe(file.name)
  } finally {
    wrapper.unmount()
  }
})

it('keeps a newer document when an older read resolves afterwards', async () => {
  const older = fileInfo('/notes/older.md', 'older.md')
  const newer = fileInfo('/notes/newer.md', 'newer.md')
  let finishOlder!: (file: typeof older) => void
  const olderRead = new Promise<typeof older>(resolve => { finishOlder = resolve })
  setTauriInvokeHandler((_command, args) => args?.filePath === older.path ? olderRead : newer)

  const { wrapper, router, history } = await mountPreview(older.path)
  try {
    await router.replace({ query: { file: newer.path } })
    await flushPromises()
    expect(wrapper.get('.md-file-name').text()).toBe(newer.name)

    finishOlder(older)
    await flushPromises()
    expect(wrapper.get('.md-file-name').text()).toBe(newer.name)
    expect(history.recentFiles.map(file => file.path)).toEqual([newer.path])
  } finally {
    wrapper.unmount()
  }
})

it('clears the previously displayed document and stops polling after access is denied', async () => {
  const file = fileInfo('/notes/allowed.md', 'allowed.md')
  setTauriInvokeHandler(() => file)
  const { wrapper, router, history } = await mountPreview(file.path)
  try {
    await flushPromises()
    expect(wrapper.text()).toContain(file.name)
    setTauriInvokeHandler(() => { throw new Error('Permission denied') })
    await router.replace({ query: { file: '/notes/restricted.md' } })
    await flushPromises()
    expect(wrapper.find('.md-file-path').exists()).toBe(false)
    expect(history.recentFiles.map(item => item.path)).toEqual([file.path])
    expect(invokeMock.mock.calls.filter(([name]) => name === 'read_markdown_file')).toHaveLength(2)
  } finally { wrapper.unmount() }
})

it('reports unreadable documents in English without echoing backend details', async () => {
  const previous = i18n.global.locale.value
  i18n.global.locale.value = 'en-US'
  setTauriInvokeHandler(() => { throw new Error('文件访问被拒绝，已停止读取。') })
  const { wrapper } = await mountPreview('/notes/私有.md')
  try {
    await flushPromises()
    expect(showError).toHaveBeenLastCalledWith(expect.stringContaining('permissions'))
  } finally {
    wrapper.unmount()
    i18n.global.locale.value = previous
  }
})

it('discards a pending read when the user cancels a large preview', async () => {
  const file = fileInfo('/notes/large.md', 'large.md')
  let finish!: (result: typeof file) => void
  setTauriInvokeHandler(() => new Promise<typeof file>(resolve => { finish = resolve }))
  const { wrapper, router, history } = await mountPreview()
  try {
    await router.replace({ query: { file: file.path } })
    await flushPromises()
    await wrapper.get('.md-loading-state button').trigger('click')
    finish(file)
    await flushPromises()
    expect(history.recentFiles).toHaveLength(0)
    expect(wrapper.get('.md-file-name').text()).not.toContain(file.name)
    expect(router.currentRoute.value.query.file).toBeUndefined()
  } finally { wrapper.unmount() }
})

it('exposes separate named buttons to open or forget a recent file', async () => {
  const { wrapper, history } = await mountPreview()
  try {
    history.addRecentFile('/notes/a.md', 'a.md')
    history.addRecentFile('/notes/b.md', 'b.md')
    await wrapper.vm.$nextTick()
    const card = wrapper.get('.recent-card')
    expect(card.findAll('button')).toHaveLength(2)
    const remove = card.get('button.recent-card-remove')
    expect(remove.attributes('aria-label')).toContain('b.md')
    await remove.trigger('click')
    expect(history.recentFiles.map(f => f.name)).toEqual(['a.md'])
    expect(invokeMock.mock.calls.some(([name]) => name === 'read_markdown_file')).toBe(false)
  } finally { wrapper.unmount() }
})

it('only lets the current diagram request write to a mounted document', async () => {
  const pinia = createPinia()
  const preferences = usePreferencesStore(pinia)
  preferences.themeMode = 'light'
  const finish: Array<(result: { svg: string }) => void> = []
  renderDiagram.mockImplementation(() => new Promise(resolve => finish.push(resolve)))
  const wrapper = shallowMount(MarkdownDocumentViewer, {
    props: { content: '' },
    global: { plugins: [pinia, i18n] },
  })
  try {
    await wrapper.setProps({ content: ['# Diagram', '', '```mermaid', 'graph TD', 'A-->B', '```'].join('\n') })
    expect(wrapper.get('.md-mermaid-container .md-mermaid-raw').attributes('data-source')).toBeTruthy()
    await vi.waitFor(() => expect(finish).toHaveLength(1))
    preferences.themeMode = 'dark'
    await vi.waitFor(() => expect(finish).toHaveLength(2))
    const viewport = wrapper.get('.md-mermaid-viewport').element
    finish[1]!({ svg: '<svg data-theme="dark"></svg>' })
    await flushPromises()
    finish[0]!({ svg: '<svg data-theme="light"></svg>' })
    await flushPromises()
    expect(viewport.querySelector('svg')?.getAttribute('data-theme')).toBe('dark')

    preferences.themeMode = 'light'
    await vi.waitFor(() => expect(finish).toHaveLength(3))
    wrapper.unmount()
    finish[2]!({ svg: '<svg data-theme="late"></svg>' })
    await flushPromises()
    expect(viewport.querySelector('svg')?.getAttribute('data-theme')).toBe('dark')
  } finally {
    if (wrapper.exists()) wrapper.unmount()
    renderDiagram.mockReset()
  }
})
