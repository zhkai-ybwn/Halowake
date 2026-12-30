import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, shallowMount } from '@vue/test-utils'
import { NDropdown } from 'naive-ui'
import CodexReportView from '../CodexReportView.vue'
import CodexReportFilterStrip from '../components/CodexReportFilterStrip.vue'
import CodexSessionList from '../components/CodexSessionList.vue'
import { loadCodexProjects, loadCodexReportSessions } from '@/services/codex-report-service'
import { renderWorkRecord, sessionSelectionKey } from '@/utils/codex-report'
import type { CodexReportSession } from '@/types/codex-report'
import type { FullReportCopyRequest } from '../work-record.worker'

vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ t: (key: string) => key }) }))
const { reportIssue, reportWarning } = vi.hoisted(() => ({ reportIssue: vi.fn(), reportWarning: vi.fn() }))
vi.mock('naive-ui', async importOriginal => ({
  ...await importOriginal<typeof import('naive-ui')>(),
  useMessage: () => ({ warning: reportWarning, error: reportIssue, success: vi.fn() }),
}))
vi.mock('@/services/codex-report-service', () => ({
  loadCodexProjects: vi.fn(), loadCodexReportSessions: vi.fn(), loadCodexReportTemplates: vi.fn(),
}))
vi.mock('@/utils/codex-report', async importOriginal => {
  const utils = await importOriginal<typeof import('@/utils/codex-report')>()
  return { ...utils, renderWorkRecord: vi.fn(utils.renderWorkRecord) }
})

const makeSession = (projectName: string, assistantMessages = ['answer']): CodexReportSession => ({
  id: projectName, provider: 'codex', projectName, cwd: `D:/${projectName}`,
  startedAt: '2026-07-01T01:00:00.000Z', endedAt: '2026-07-01T02:00:00.000Z',
  userMessages: ['question'], assistantMessages,
})
const mountView = () => shallowMount(CodexReportView, { global: { stubs: { Icon: true } } })
const record = (wrapper: ReturnType<typeof mountView>) => wrapper.findComponent({ name: 'CodexReportEditor' }).props('workRecord') as string

beforeEach(() => {
  localStorage.clear()
  vi.mocked(renderWorkRecord).mockClear()
  reportWarning.mockClear()
  vi.mocked(loadCodexProjects).mockReset().mockResolvedValue([])
  vi.mocked(loadCodexReportSessions).mockReset()
  vi.mocked(loadCodexReportSessions).mockResolvedValue([makeSession('first'), makeSession('second'), makeSession('partial', [])])
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  vi.useRealTimers()
})

describe('work report filter state', () => {
  it('only requests the full project inventory when opening the filter, including after a date change', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    let finish!: (rows: Awaited<ReturnType<typeof loadCodexProjects>>) => void
    vi.mocked(loadCodexProjects).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const wrapper = mountView()
    try {
      await flushPromises()
      const strip = wrapper.findComponent(CodexReportFilterStrip)
      expect(strip.props('allProjectCount')).toBeNull()
      const start = new Date(2026, 6, 2).getTime()
      strip.vm.$emit('update:dateRange', [start, start])
      await wrapper.vm.$nextTick()
      await vi.advanceTimersByTimeAsync(151)
      expect(loadCodexReportSessions).toHaveBeenCalledTimes(2)
      expect(loadCodexProjects).not.toHaveBeenCalled()
      strip.vm.$emit('open-project-modal')
      await wrapper.vm.$nextTick()
      const modal = wrapper.findComponent({ name: 'CodexProjectFilterModal' })
      expect(modal.props('loading')).toBe(true)
      expect(loadCodexProjects).toHaveBeenCalledTimes(1)
      finish([{ name: 'other', cwd: 'D:/other', sessionCount: 1 }])
      await flushPromises()
      expect(modal.props('loading')).toBe(false)
      expect(strip.props('allProjectCount')).toBe(4)
      modal.vm.$emit('update:show', false)
      await wrapper.vm.$nextTick()
      strip.vm.$emit('open-project-modal')
      await flushPromises()
      expect(loadCodexProjects).toHaveBeenCalledTimes(1)
      modal.vm.$emit('update:show', false)
      wrapper.findComponent({ name: 'CodexSessionList' }).vm.$emit('load')
      await flushPromises()
      expect(loadCodexProjects).toHaveBeenCalledTimes(1)
      expect(strip.props('allProjectCount')).toBeNull()
      strip.vm.$emit('open-project-modal')
      await flushPromises()
      expect(loadCodexProjects).toHaveBeenCalledTimes(2)
      expect(strip.props('allProjectCount')).toBe(3)
    } finally { wrapper.unmount() }
  })

  it('uses the UI translation for a failed load and clears the copy source', async () => {
    vi.mocked(loadCodexReportSessions).mockRejectedValueOnce(new Error('读取失败'))
    const wrapper = mountView()
    try {
      await flushPromises()
      expect(reportIssue).toHaveBeenCalledWith('codexReport.loadFailed')
      expect(record(wrapper)).toBe('')
    } finally { wrapper.unmount() }
  })

  it('switches report language without rewriting templates or other language drafts', async () => {
    const wrapper = mountView()
    await flushPromises()
    const editor = wrapper.findComponent({ name: 'CodexReportEditor' })
    wrapper.findComponent({ name: 'CodexPromptDrawer' }).vm.$emit('update:activePrompt', '保留 custom')
    editor.vm.$emit('update:workRecord', '原稿')
    editor.vm.$emit('update:outputLanguage', 'en-US')
    await flushPromises()
    expect(record(wrapper)).toContain('## Summary')
    expect(editor.props('webAiPrompt')).toBe('保留 custom')
    editor.vm.$emit('update:outputLanguage', 'zh-CN')
    await flushPromises()
    expect(record(wrapper)).toBe('原稿')
    wrapper.unmount()
  })

  it('keeps daily drafts scoped to the loaded local range and provider, even while loading', async () => {
    const wrapper = mountView()
    await flushPromises()
    const editor = wrapper.findComponent({ name: 'CodexReportEditor' })
    const filter = wrapper.findComponent(CodexReportFilterStrip)
    async function change(day: number, provider: string) {
      const start = new Date(2026, 11, day).getTime()
      filter.vm.$emit('update:dateRange', [start, start])
      filter.vm.$emit('update:selectedProvider', provider)
      await wrapper.vm.$nextTick()
      expect(editor.props('busy')).toBe(true)
      await new Promise(resolve => setTimeout(resolve, 175))
      await flushPromises()
      expect(editor.props('scopeLabel')).toContain('2026-12-' + day)
    }
    try {
      await change(20, 'codex')
      editor.vm.$emit('update:workRecord', 'draft A')
      await change(21, 'codex')
      expect(record(wrapper)).not.toContain('draft A')
      editor.vm.$emit('update:workRecord', 'draft B')
      await change(20, 'claude')
      expect(record(wrapper)).not.toContain('draft')
      await change(20, 'codex')
      expect(record(wrapper)).toBe('draft A')
      await change(21, 'codex')
      expect(record(wrapper)).toBe('draft B')
    } finally { wrapper.unmount() }
  })

  it('attributes a cross-year session once by its local start and discloses the rule', async () => {
    const dec = new Date(2026, 11, 31, 23, 55)
    const jan = new Date(2027, 0, 1, 0, 10)
    const full = { ...makeSession('overlap'), startedAt: dec.toISOString(), endedAt: jan.toISOString() }
    vi.mocked(loadCodexReportSessions).mockResolvedValue([full])
    const wrapper = mountView()
    await flushPromises()
    const from = new Date(2026, 11, 1).getTime()
    wrapper.findComponent(CodexReportFilterStrip).vm.$emit('update:dateRange', [from, new Date(2027, 0, 31).getTime()])
    await new Promise(resolve => setTimeout(resolve, 180))
    await flushPromises()
    const editor = wrapper.findComponent({ name: 'CodexReportEditor' })
    expect(editor.props('months')).toMatchObject([{ label: '2026-12', count: 1 }])
    expect(record(wrapper)).toContain('开始月')
    expect(record(wrapper)).toContain('2027-01-01')
    expect(record(wrapper).match(/项目：overlap/g)).toHaveLength(1)
    wrapper.unmount()
  })

  it('keeps same-name projects separate in drafts, preview, persisted filters and full copy', async () => {
    const a = { ...makeSession('app', ['alpha-only']), cwd: 'D:/A/app' }
    const b = { ...makeSession('app', ['beta-only']), cwd: 'D:/B/app' }
    const missing = { ...makeSession('app', ['unknown-only']), cwd: null }
    vi.mocked(loadCodexReportSessions).mockResolvedValue([a, b, missing])
    vi.mocked(loadCodexProjects).mockResolvedValue([{ name: 'app', cwd: 'd:\\A\\app\\', sessionCount: 1 }])
    const wrapper = mountView()
    await flushPromises()
    const modal = wrapper.findComponent({ name: 'CodexProjectFilterModal' })
    expect(modal.props('projects')).toHaveLength(3)
    expect(record(wrapper)).toContain('涉及项目：3')
    expect(record(wrapper)).toContain('D:/A/app')
    const editor = wrapper.findComponent({ name: 'CodexReportEditor' })
    editor.vm.$emit('update:workRecord', 'draft with beta-only')
    modal.vm.$emit('update:selectedProjects', ['path:d:/a/app'])
    await flushPromises()
    expect(record(wrapper)).toContain('alpha-only')
    expect(record(wrapper)).not.toContain('beta-only')
    expect(record(wrapper)).not.toContain('unknown-only')
    expect(wrapper.findComponent({ name: 'CodexSessionList' }).props('includedSessions')).toEqual([a])
    const worker = {
      onmessage: null as ((event: {data: string}) => void) | null,
      postMessage: vi.fn((request: FullReportCopyRequest) => {
        worker.onmessage?.({ data: renderWorkRecord(request.sessions, ...request.range) })
      }),
      terminate: vi.fn(),
    }
    vi.stubGlobal('Worker', vi.fn(function () { return worker }))
    vi.stubGlobal('ClipboardItem', undefined)
    const write = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue(undefined)
    editor.vm.$emit('copy-full-report')
    await flushPromises()
    expect(worker.postMessage.mock.calls[0]?.[0].sessions).toEqual([a])
    expect(write.mock.calls[0]?.[0]).not.toContain('beta-only')
    wrapper.unmount()
    const restored = mountView()
    await flushPromises()
    expect(record(restored)).toContain('alpha-only')
    expect(record(restored)).not.toContain('beta-only')
    restored.unmount()
  })

  it('asks for a new selection instead of expanding a saved ambiguous project name', async () => {
    localStorage.setItem('lumina.codex-report.selected-projects.v1', JSON.stringify({ version: 2, projects: ['app'] }))
    vi.mocked(loadCodexReportSessions).mockResolvedValue(['A', 'B'].map(part => ({ ...makeSession('app'), cwd: '/'+part+'/app' })))
    const wrapper = mountView()
    await flushPromises()
    expect(wrapper.findComponent({ name: 'CodexProjectFilterModal' }).props('show')).toBe(true)
    expect(wrapper.findComponent({ name: 'CodexSessionList' }).props('includedSessions')).toEqual([])
    wrapper.unmount()
  })

  it.each(['{', '{"version":3,"projects":"invalid"}', '{"version":4,"projects":["app"]}'])(
    'asks for a selection when the saved project filter cannot be interpreted (%s)', async raw => {
      localStorage.setItem('lumina.codex-report.selected-projects.v1', raw)
      const wrapper = mountView()
      await flushPromises()
      expect(wrapper.findComponent({ name: 'CodexProjectFilterModal' }).props('show')).toBe(true)
      expect(wrapper.findComponent({ name: 'CodexSessionList' }).props('includedSessions')).toEqual([])
      wrapper.unmount()
    })

  it('does not migrate a name to a path from an incomplete project inventory', async () => {
    localStorage.setItem('lumina.codex-report.selected-projects.v1', JSON.stringify({ version: 2, projects: ['app'] }))
    vi.mocked(loadCodexProjects).mockImplementationOnce(async warn => {
      warn?.(['source unavailable'])
      return []
    })
    vi.mocked(loadCodexReportSessions).mockResolvedValue([makeSession('app')])
    const wrapper = mountView()
    await flushPromises()
    expect(wrapper.findComponent({ name: 'CodexProjectFilterModal' }).props('show')).toBe(true)
    expect(wrapper.findComponent({ name: 'CodexSessionList' }).props('includedSessions')).toEqual([])
    wrapper.unmount()
  })

  it('refreshes generated text after project/keyword filters and manual exclusion', async () => {
    const wrapper = mountView()
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：2')
    expect(renderWorkRecord).toHaveBeenCalledTimes(1)
    wrapper.findComponent({ name: 'CodexProjectFilterModal' }).vm.$emit('update:selectedProjects', ['path:d:/second'])
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：1')
    expect(record(wrapper)).not.toContain('项目：first')
    wrapper.findComponent({ name: 'CodexReportFilterStrip' }).vm.$emit('update:keyword', 'no-match')
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：0')
    wrapper.findComponent({ name: 'CodexReportFilterStrip' }).vm.$emit('update:keyword', '')
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：1')
    wrapper.findComponent({ name: 'CodexSessionList' }).vm.$emit('update:includedIds', [])
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：0')
    wrapper.unmount()
  })

  it('applies auto exclusion immediately and preserves manual Markdown', async () => {
    const wrapper = mountView()
    await flushPromises()
    const strip = wrapper.findComponent({ name: 'CodexReportFilterStrip' })
    strip.vm.$emit('update:autoExcludeInvalid', false)
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：3')
    wrapper.findComponent({ name: 'CodexReportEditor' }).vm.$emit('update:workRecord', 'manually edited')
    strip.vm.$emit('update:autoExcludeInvalid', true)
    await flushPromises()
    expect(record(wrapper)).toBe('manually edited')
    expect(reportWarning).toHaveBeenCalledWith('codexReport.filtersChangedAfterEdit')
    reportWarning.mockClear()
    const editor = wrapper.findComponent({ name: 'CodexReportEditor' })
    editor.vm.$emit('update:outputLanguage', 'en-US')
    await flushPromises()
    strip.vm.$emit('update:autoExcludeInvalid', false)
    await flushPromises()
    expect(reportWarning).not.toHaveBeenCalled()
    editor.vm.$emit('update:workRecord', 'English draft')
    strip.vm.$emit('update:autoExcludeInvalid', true)
    await flushPromises()
    expect(reportWarning).toHaveBeenCalledWith('codexReport.filtersChangedAfterEdit')
    expect(record(wrapper)).toBe('English draft')
    expect(wrapper.findComponent({ name: 'CodexSessionList' }).props('includedSessions')).toHaveLength(2)
    wrapper.unmount()
  })

  it('ignores a slower obsolete response', async () => {
    let resolveOld!: (sessions: CodexReportSession[]) => void
    vi.mocked(loadCodexReportSessions).mockReturnValueOnce(new Promise(resolve => { resolveOld = resolve }))
    const wrapper = mountView()
    await flushPromises()
    wrapper.findComponent({ name: 'CodexReportFilterStrip' }).vm.$emit('update:dateRange', [new Date(2026, 6, 1).getTime(), new Date(2026, 8, 30).getTime()])
    await flushPromises()
    await new Promise(resolve => setTimeout(resolve, 180))
    await flushPromises()
    resolveOld([makeSession('obsolete')])
    await flushPromises()
    expect(record(wrapper)).not.toContain('obsolete')
    expect(record(wrapper)).toContain('2026-07-01～2026-07-31')
    wrapper.unmount()
  })
  it('excludes every project for [] and restores all for null', async () => {
    const wrapper = mountView()
    await flushPromises()
    const modal = wrapper.findComponent({ name: 'CodexProjectFilterModal' })
    modal.vm.$emit('update:selectedProjects', [])
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：0')
    modal.vm.$emit('update:selectedProjects', null)
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：2')
    wrapper.unmount()
  })
  it('presents partial-source warnings while keeping usable sessions', async () => {
    vi.mocked(loadCodexReportSessions).mockImplementation(async (_query, onWarnings) => {
      onWarnings?.(['OpenCode fixture database is unavailable'])
      return [makeSession('usable')]
    })
    const wrapper = mountView()
    await flushPromises()
    expect(record(wrapper)).toContain('usable')
    expect(wrapper.find('[role="status"]').text()).toContain('OpenCode fixture database')
    wrapper.unmount()
  })

  it('migrates the legacy all selection and preserves an explicit empty selection across reloads', async () => {
    const key = 'lumina.codex-report.selected-projects.v1'
    localStorage.setItem(key, '[]')
    const legacy = mountView()
    await flushPromises()
    expect(record(legacy)).toContain('纳入会话总数：2')
    legacy.findComponent({ name: 'CodexProjectFilterModal' }).vm.$emit('update:selectedProjects', [])
    await flushPromises()
    expect(JSON.parse(localStorage.getItem(key)!).projects).toEqual([])
    legacy.unmount()
    const current = mountView()
    await flushPromises()
    expect(record(current)).toContain('纳入会话总数：0')
    current.unmount()
  })

  it('generates only the selected month, retains its draft, and copies the whole selection', async () => {
    const first = { ...makeSession('july'), endedAt: new Date(2026, 7, 1, 10).toISOString() }
    const later = {
      ...makeSession('august'),
      startedAt: new Date(2026, 7, 10, 9).toISOString(),
      endedAt: new Date(2026, 7, 10, 10).toISOString(),
    }
    const omitted = { ...later, id: 'omitted', projectName: 'omitted' }
    const wrapper = mountView()
    await flushPromises()
    vi.mocked(renderWorkRecord).mockClear()
    vi.mocked(loadCodexReportSessions).mockResolvedValue([later, omitted, first])

    const from = new Date(2026, 6, 1).getTime()
    const to = new Date(2026, 7, 31, 23, 59, 59, 999).getTime()
    wrapper.findComponent({ name: 'CodexReportFilterStrip' }).vm.$emit('update:dateRange', [from, to])
    await new Promise(resolve => setTimeout(resolve, 180))
    await flushPromises()

    const editor = wrapper.findComponent({ name: 'CodexReportEditor' })
    expect((editor.props('months') as { label: string }[]).map(month => month.label)).toEqual(['2026-08', '2026-07'])
    expect(record(wrapper)).toContain('项目：august')
    expect(record(wrapper)).not.toContain('项目：july')
    expect(renderWorkRecord).toHaveBeenCalledTimes(1)

    editor.vm.$emit('select-month', from)
    await flushPromises()
    expect(record(wrapper)).toContain('项目：july')
    expect(record(wrapper)).not.toContain('项目：august')
    expect(renderWorkRecord).toHaveBeenCalledTimes(2)

    wrapper.findComponent({ name: 'CodexSessionList' }).vm.$emit('update:includedIds', [first, later].map(sessionSelectionKey))
    await flushPromises()
    expect(renderWorkRecord).toHaveBeenCalledTimes(2)

    editor.vm.$emit('update:workRecord', 'July draft')
    editor.vm.$emit('select-month', new Date(2026, 7, 1).getTime())
    await flushPromises()
    editor.vm.$emit('select-month', from)
    await flushPromises()
    expect(record(wrapper)).toBe('July draft')
    expect(loadCodexReportSessions).toHaveBeenCalledTimes(2)

    const write = vi.spyOn(navigator.clipboard, 'write').mockResolvedValue(undefined)
    const clipboardItem = vi.fn(function (contents: Record<string, Promise<Blob>>) { return { contents } })
    const worker = {
      onmessage: null as ((event: { data: string }) => void) | null,
      postMessage: vi.fn((request: FullReportCopyRequest) => {
        worker.onmessage?.({ data: `${request.prompt}\n${renderWorkRecord(request.sessions, ...request.range)}` })
      }),
      terminate: vi.fn(),
    }
    vi.stubGlobal('ClipboardItem', clipboardItem)
    vi.stubGlobal('Worker', vi.fn(function () { return worker }))
    editor.vm.$emit('copy-full-report')
    await flushPromises()
    expect(worker.postMessage.mock.calls[0]?.[0]).toEqual({
      range: [from, to], sessions: [later, first], outputLanguage: 'zh-CN', prompt: 'codexReport.workOutcomesPrompt',
    })
    expect(write).toHaveBeenCalledOnce()
    const copied = await clipboardItem.mock.calls[0][0]['text/plain']
    expect(await copied.text()).toContain('2026-07-01～2026-08-31')
    expect(worker.terminate).toHaveBeenCalledOnce()
    wrapper.unmount()
  })
})

describe('work report date shortcuts and session list', () => {
  it('uses local calendar boundaries for week, month, and year shortcuts', () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date(2026, 10, 27, 12))
    const wrapper = shallowMount(CodexReportFilterStrip, {
      props: {
        dateRange: null, selectedProvider: 'all', selectedProjects: null,
        allProjectCount: 0, keyword: '', autoExcludeInvalid: true,
      },
      global: { stubs: { Icon: true } },
    })
    const dropdown = wrapper.getComponent(NDropdown)
    const end = new Date(2026, 10, 27, 23, 59, 59, 999).getTime()
    for (const [key, date] of [
      ['week', new Date(2026, 10, 23)], ['month', new Date(2026, 10, 1)],
      ['year', new Date(2026, 0, 1)], ['trailingYear', new Date(2025, 10, 28)],
    ] as const) {
      dropdown.vm.$emit('select', key)
      expect(wrapper.emitted('update:dateRange')?.at(-1)).toEqual([[date.getTime(), end]])
    }
    wrapper.unmount()
  })

  it('moves a bounded set of mounted cards as the session list scrolls', async () => {
    const sessions = Array.from({ length: 1000 }, (_, index) => makeSession(`project-${index}`))
    const wrapper = shallowMount(CodexSessionList, {
      props: {
        loading: false, sessions, filteredSessions: sessions, includedSessions: [sessions[0]],
        excludedSessions: sessions.slice(1), listSessions: sessions, includedIds: [sessionSelectionKey(sessions[0]!)],
        sessionView: 'all', selectedProjects: null, allProjectCount: 1000,
      },
      global: { stubs: { Icon: true }, renderStubDefaultSlot: true },
    })
    const viewport = wrapper.get<HTMLElement>('.session-list-container')
    Object.defineProperty(viewport.element, 'clientHeight', { value: 500 })
    await viewport.trigger('scroll')
    expect(wrapper.findAll('.session-card')).toHaveLength(11)
    expect(wrapper.get('.session-card.is-included').text()).toContain('project-0')

    viewport.element.scrollTop = 10_000
    await viewport.trigger('scroll')
    expect(wrapper.findAll('.session-card')).toHaveLength(17)
    expect(wrapper.findAll('.session-card').some(card => card.text().includes('project-100'))).toBe(true)

    viewport.element.scrollTop = 0
    await viewport.trigger('scroll')
    expect(wrapper.get('.session-card.is-included').text()).toContain('project-0')
    wrapper.unmount()
  })
})
