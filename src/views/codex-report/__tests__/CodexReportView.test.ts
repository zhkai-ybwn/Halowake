import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, shallowMount } from '@vue/test-utils'
import { NDropdown } from 'naive-ui'
import CodexReportView from '../CodexReportView.vue'
import CodexReportFilterStrip from '../components/CodexReportFilterStrip.vue'
import CodexSessionList from '../components/CodexSessionList.vue'
import { loadCodexProjects, loadCodexReportSessions } from '@/services/codex-report-service'
import { renderWorkRecord } from '@/utils/codex-report'
import type { CodexReportSession } from '@/types/codex-report'
import type { FullReportCopyRequest } from '../work-record.worker'

vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ t: (key: string) => key }) }))
vi.mock('naive-ui', async importOriginal => ({
  ...await importOriginal<typeof import('naive-ui')>(),
  useMessage: () => ({ warning: vi.fn(), error: vi.fn(), success: vi.fn() }),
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
  vi.mocked(loadCodexProjects).mockResolvedValue([])
  vi.mocked(loadCodexReportSessions).mockReset()
  vi.mocked(loadCodexReportSessions).mockResolvedValue([makeSession('first'), makeSession('second'), makeSession('partial', [])])
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  vi.useRealTimers()
})

describe('work report filter state', () => {
  it('refreshes generated text after project/keyword filters and manual exclusion', async () => {
    const wrapper = mountView()
    await flushPromises()
    expect(record(wrapper)).toContain('纳入会话总数：2')
    expect(renderWorkRecord).toHaveBeenCalledTimes(1)
    wrapper.findComponent({ name: 'CodexProjectFilterModal' }).vm.$emit('update:selectedProjects', ['second'])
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

    wrapper.findComponent({ name: 'CodexSessionList' }).vm.$emit('update:includedIds', ['codex:july', 'codex:august'])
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
      range: [from, to], sessions: [later, first], prompt: 'codexReport.workOutcomesPrompt',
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
        excludedSessions: sessions.slice(1), listSessions: sessions, includedIds: ['codex:project-0'],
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
