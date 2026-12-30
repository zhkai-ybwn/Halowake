<template>
  <div class="codex-report-page">
    <!-- macOS Workbench Topbar -->
    <WorkbenchTopbar>
      <WorkbenchIdentity :label="t('codexReport.eyebrow')" :value="t('codexReport.title')" />
      <div class="toolbar-tags" :aria-label="t('codexReport.results')">
        <WorkbenchTag v-if="sessions.length" :label="t('codexReport.totalLabel')" :value="sessions.length" />
        <WorkbenchTag v-if="sessions.length" :label="t('codexReport.includedLabel')" :value="includedSessions.length" tone="primary" />
        <WorkbenchTag v-if="sessions.length" :label="t('codexReport.projectsLabel')" :value="includedProjects" />
        <WorkbenchTag v-if="sessions.length && timeRange !== '—'" :label="t('codexReport.timeRangeLabel')" :value="timeRange" />
      </div>

      <template #actions>
        <WorkbenchButton :disabled="loading" variant="primary" @click="reloadReport">
          <Icon icon="solar:refresh-linear" :class="{ 'spin-anim': loading }" />
          {{ loading ? t('codexReport.loading') : t('codexReport.load') }}
        </WorkbenchButton>
        <WorkbenchButton :disabled="loading || !reportScope?.sessions.length" @click="generateWorkRecord">
          <Icon icon="solar:notes-linear" />
          {{ t('codexReport.generate') }}
        </WorkbenchButton>
        <WorkbenchButton @click="promptDrawerOpen = true">
          <Icon icon="solar:document-text-linear" />
          {{ t('codexReport.promptTemplate') }}
        </WorkbenchButton>
      </template>
    </WorkbenchTopbar>

    <!-- macOS Filter & Control Strip -->
    <CodexReportFilterStrip
      v-model:date-range="dateRange"
      v-model:selected-provider="selectedProvider"
      v-model:keyword="keyword"
      v-model:auto-exclude-invalid="autoExcludeInvalid"
      :selected-projects="selectedProjects"
      :all-project-count="projectCount"
      @open-project-modal="openProjectFilter"
    />

    <div v-if="loadWarnings.length" class="report-warning" role="status">
      {{ t('codexReport.partialLoad') }}
      <ul><li v-for="warning in loadWarnings" :key="warning">{{ warning }}</li></ul>
    </div>

    <!-- macOS Split Workspace Shell -->
    <section class="workspace-shell">
      <!-- Left Panel: Session Source List -->
      <CodexSessionList
        v-model:included-ids="includedIds"
        v-model:session-view="sessionView"
        :loading="loading"
        :sessions="sessions"
        :filtered-sessions="filteredSessions"
        :included-sessions="includedSessions"
        :excluded-sessions="excludedSessions"
        :list-sessions="listSessions"
        :selected-projects="selectedProjects"
        :all-project-count="projectCount"
        @load="reloadReport"
        @reset-projects="selectedProjects = null"
      />

      <!-- Right Panel: Editor / Preview Detail Area -->
      <CodexReportEditor
        v-model:work-record="workRecord"
        v-model:output-language="outputLanguage"
        v-model:editor-mode="editorMode"
        :web-ai-prompt="webAiPrompt"
        :busy="loading"
        :scope-label="scopeLabel"
        :months="reportMonths"
        :active-month="activeMonth?.key"
        :can-copy-full-report="!loading && !!includedSessions.length"
        :copying-full-report="copyingFullReport"
        @select-month="selectedMonth = $event"
        @copy-full-report="copyFullReport"
      />
    </section>

    <!-- macOS Project Filter Sheet Modal -->
    <CodexProjectFilterModal
      v-model:show="projectModalOpen"
      v-model:selected-projects="selectedProjects"
      :projects="allProjectList"
      :loading="projectsLoading"
    />

    <!-- macOS Prompt Template Drawer -->
    <CodexPromptDrawer
      v-model:show="promptDrawerOpen"
      v-model:active-prompt="webAiPrompt"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowReactive, shallowRef, watch } from 'vue'
import { useMessage } from 'naive-ui'
import WorkbenchTopbar from '@/components/workbench/WorkbenchTopbar.vue'
import WorkbenchIdentity from '@/components/workbench/WorkbenchIdentity.vue'
import WorkbenchTag from '@/components/workbench/WorkbenchTag.vue'
import WorkbenchButton from '@/components/workbench/WorkbenchButton.vue'
import { loadCodexProjects, loadCodexReportSessions } from '@/services/codex-report-service'
import { useLocale } from '@/composables/useLocale'
import type { AiToolProvider, CodexProjectInfo, CodexReportSession } from '@/types/codex-report'
import {
  DEFAULT_WEB_AI_PROMPT,
  formatReportDate,
  formatSessionTime,
  getProjectName,
  getProviderLabel,
  reportProjectKey,
  hasWorkContent,
  sessionSelectionKey,
  matchesKeyword,
  renderWorkRecord,
} from '@/utils/codex-report'
import CodexReportFilterStrip from './components/CodexReportFilterStrip.vue'
import CodexSessionList from './components/CodexSessionList.vue'
import CodexReportEditor from './components/CodexReportEditor.vue'
import CodexProjectFilterModal from './components/CodexProjectFilterModal.vue'
import CodexPromptDrawer from './components/CodexPromptDrawer.vue'
import type { FullReportCopyRequest } from './work-record.worker'

type SessionView = 'all' | 'included' | 'excluded'
type EditorMode = 'markdown' | 'preview'
type DateRange = [number, number]
type LoadedReport = { range: DateRange; provider: AiToolProvider; sessions: CodexReportSession[] }
type ReportMonth = { key: number; label: string; count: number; sessions: CodexReportSession[] }
type ReportScope = { key: string; range: DateRange; sessions: CodexReportSession[] }

const SELECTED_PROJECTS_KEY = 'lumina.codex-report.selected-projects.v1'

const message = useMessage()
const { t } = useLocale()

const today = new Date()
today.setHours(0, 0, 0, 0)

const dateRange = ref<DateRange | null>([today.getTime(), today.setHours(23, 59, 59, 999)])
const selectedProvider = ref<AiToolProvider>('all')
const loadedReport = shallowRef<LoadedReport | null>(null)
const sessions = computed(() => loadedReport.value?.sessions ?? [])
const includedIds = ref<string[]>([])
const loading = ref(false)
let loadSequence = 0
let loadTimer: ReturnType<typeof setTimeout> | undefined

const availableProjects = ref<CodexProjectInfo[]>([])
const projectsLoading = ref(false)
const projectsLoaded = ref(false)
const projectWarnings = ref<string[]>([])
const sessionWarnings = ref<string[]>([])
const loadWarnings = computed(() => [...new Set([...projectWarnings.value, ...sessionWarnings.value])])
let legacyNames: string[] | undefined
let invalidSelection = false
let projectLoadFailed = false
const selectedProjects = ref<string[] | null>(readSavedProjects())
const projectModalOpen = ref(invalidSelection)

const keyword = ref('')
const autoExcludeInvalid = ref(true)
const sessionView = ref<SessionView>('all')
const editorMode = ref<EditorMode>('markdown')
const selectedMonth = ref<number>()
const drafts = shallowReactive(new Map<string, { text: string; original: string }>())
let warnedDraftKey: string | undefined
const copyingFullReport = ref(false)
let cancelFullCopy: (() => void) | undefined
let disposed = false
const promptDrawerOpen = ref(false)
const webAiPrompt = ref(DEFAULT_WEB_AI_PROMPT)
const outputLanguage = ref<'zh-CN' | 'en-US'>('zh-CN')
watch(outputLanguage, () => cancelFullCopy?.())

const allProjectList = computed<CodexProjectInfo[]>(() => {
  const map = new Map<string, CodexProjectInfo>()
  for (const p of availableProjects.value) {
    if (!p.name) continue
    const key = reportProjectKey(p)
    const existing = map.get(key)
    if (!existing) {
      map.set(key, {
        ...p,
        providers: p.providers || (p.provider ? [p.provider] : []),
      })
    } else {
      const combinedProviders = Array.from(
        new Set([...(existing.providers || []), ...(p.providers || []), ...(p.provider ? [p.provider] : [])])
      )
      map.set(key, {
        name: p.name,
        cwd: existing.cwd || p.cwd,
        sessionCount: (existing.sessionCount || 0) + (p.sessionCount || 0),
        lastActiveAt: [existing.lastActiveAt, p.lastActiveAt].filter(Boolean).sort().at(-1) ?? null,
        provider: combinedProviders.length === 1 ? combinedProviders[0] : 'multi',
        providers: combinedProviders,
      })
    }
  }
  for (const s of sessions.value) {
    const name = s.projectName || getProjectName(s.cwd)
    const key = reportProjectKey(s)
    const existing = map.get(key)
    if (!existing) {
      map.set(key, {
        name,
        cwd: s.cwd || '',
        sessionCount: 1,
        lastActiveAt: s.startedAt,
        provider: s.provider,
        providers: s.provider ? [s.provider] : [],
      })
    } else if (s.provider && !existing.providers?.includes(s.provider)) {
      existing.providers = [...(existing.providers || []), s.provider]
      if (existing.providers.length > 1) {
        existing.provider = 'multi'
      }
    }
  }
  return [...map.values()].sort((a, b) => a.name.localeCompare(b.name))
})
const projectCount = computed(() => projectsLoaded.value ? allProjectList.value.length : null)

const includedSet = computed(() => new Set(includedIds.value))
const selectedProjectSet = computed(() => selectedProjects.value === null ? null : new Set(selectedProjects.value))

const filteredSessions = computed(() =>
  sessions.value.filter(session => {
    const provider = loadedReport.value?.provider
    if (provider !== 'all' && session.provider !== provider) return false
    const matchesProj = selectedProjectSet.value === null || selectedProjectSet.value.has(reportProjectKey(session))
    return matchesProj && matchesKeyword(session, keyword.value)
  })
)

const includedSessions = computed(() =>
  filteredSessions.value.filter(session => includedSet.value.has(sessionSelectionKey(session)))
)

const excludedSessions = computed(() =>
  filteredSessions.value.filter(session => !includedSet.value.has(sessionSelectionKey(session)))
)

const listSessions = computed(() =>
  sessionView.value === 'included'
    ? includedSessions.value
    : sessionView.value === 'excluded'
      ? excludedSessions.value
      : filteredSessions.value
)

const includedProjects = computed(
  () => new Set(includedSessions.value.map(reportProjectKey)).size
)

const timeRange = computed(() => {
  const timestamps = includedSessions.value
    .flatMap(session => [session.startedAt, session.endedAt])
    .filter(Boolean)
    .sort((a, b) => Date.parse(a) - Date.parse(b))
  return timestamps.length
    ? `${formatSessionTime(timestamps[0])}–${formatSessionTime(timestamps.at(-1) ?? timestamps[0])}`
    : '—'
})

const browseByMonth = computed(() => {
  const range = loadedReport.value?.range
  if (!range) return false
  const cutoff = new Date(range[0])
  cutoff.setHours(0, 0, 0, 0)
  cutoff.setDate(cutoff.getDate() + 31)
  return range[1] >= cutoff.getTime()
})

const reportMonths = computed<ReportMonth[]>(() => {
  const range = loadedReport.value?.range
  if (!range || !browseByMonth.value) return []
  const months = new Map<number, ReportMonth>()
  for (const session of filteredSessions.value) {
    const startedAt = Date.parse(session.startedAt)
    const timestamp = Number.isFinite(startedAt) ? startedAt : range[0]
    const date = new Date(Math.max(range[0], Math.min(range[1], timestamp)))
    const key = new Date(date.getFullYear(), date.getMonth(), 1).getTime()
    const month = months.get(key)
    if (month) {
      month.sessions.push(session)
      month.count++
    } else {
      months.set(key, { key, label: formatReportDate(key).slice(0, 7), count: 1, sessions: [session] })
    }
  }
  return [...months.values()].sort((a, b) => b.key - a.key)
})

const activeMonth = computed(() => reportMonths.value.find(month => month.key === selectedMonth.value) ?? reportMonths.value[0])

const reportScope = computed<ReportScope | null>(previous => {
  const range = loadedReport.value?.range
  if (!range) return null
  const filter = JSON.stringify([
    range, loadedReport.value?.provider, selectedProjects.value?.slice().sort() ?? null, outputLanguage.value,
  ])
  if (!browseByMonth.value) return { key: 'short:' + filter, range, sessions: includedSessions.value }
  const month = activeMonth.value
  if (!month) return null
  const monthEnd = new Date(month.key)
  monthEnd.setMonth(monthEnd.getMonth() + 1)
  const key = filter + ':' + month.key
  const selected = month.sessions.filter(session => includedSet.value.has(sessionSelectionKey(session)))
  if (previous?.key === key && previous.sessions.length === selected.length &&
      selected.every((session, index) => session === previous.sessions[index])) return previous
  return { key, range: [Math.max(range[0], month.key), Math.min(range[1], monthEnd.getTime() - 1)], sessions: selected }
})

const generatedRecord = computed(() => {
  const scope = reportScope.value
  return scope ? renderWorkRecord(scope.sessions, ...scope.range, outputLanguage.value) : ''
})

const scopeLabel = computed(() => {
  const range = reportScope.value?.range
  const provider = loadedReport.value?.provider
  if (!range || !provider) return ''
  const from = formatReportDate(range[0])
  const to = formatReportDate(range[1])
  const source = provider === 'all' ? t('codexReport.allTools') : getProviderLabel(provider)
  return [from === to ? from : from + ' – ' + to, source].join(' · ')
})
const draftKey = computed(() => reportScope.value?.key ?? '')
const workRecord = computed({
  get: () => drafts.get(draftKey.value)?.text ?? generatedRecord.value,
  set: (text: string) => {
    const key = draftKey.value
    if (!key || loading.value) return
    const original = drafts.get(key)?.original ?? generatedRecord.value
    if (text === original) drafts.delete(key)
    else drafts.set(key, { text, original })
  },
})

watch(selectedProjects, val => {
  legacyNames = undefined
  cancelFullCopy?.()
  try {
    localStorage.setItem(SELECTED_PROJECTS_KEY, JSON.stringify({ version: 3, projects: val }))
  } catch {
    // Ignore storage errors
  }
}, { deep: true })

watch(
  () => [dateRange.value?.[0], dateRange.value?.[1], selectedProvider.value],
  () => {
    clearTimeout(loadTimer)
    cancelFullCopy?.()
    ++loadSequence
    if (!dateRange.value) {
      loading.value = false
      loadedReport.value = null
      selectedMonth.value = undefined
      includedIds.value = []
      return
    }
    loading.value = true
    loadTimer = setTimeout(() => { void loadSessions() }, 150)
  }
)

watch(autoExcludeInvalid, exclude => {
  const included = new Set(includedIds.value)
  for (const session of sessions.value) {
    if (hasWorkContent(session)) continue
    const key = sessionSelectionKey(session)
    if (exclude) included.delete(key)
    else included.add(key)
  }
  includedIds.value = [...included]
})

watch(reportScope, (scope, previous) => {
  if (scope?.key !== previous?.key) warnedDraftKey = undefined
  if (scope && scope.key === previous?.key && drafts.has(scope.key) && warnedDraftKey !== scope.key) {
    warnedDraftKey = scope.key
    message.warning(t('codexReport.filtersChangedAfterEdit'))
  }
}, { flush: 'post' })

onMounted(() => {
  // Only legacy names require the whole inventory to resolve paths safely.
  const sessionsReady = loadSessions()
  if (!legacyNames) {
    if (projectModalOpen.value) void fetchProjects()
    return
  }
  void Promise.allSettled([fetchProjects(), sessionsReady]).then(() => {
    if (disposed || !legacyNames) return
    const resolved: string[] = []
    let ambiguous = projectLoadFailed || !loadedReport.value || loadWarnings.value.length > 0
    for (const name of legacyNames) {
      const matches = allProjectList.value.filter(p => p.name === name)
      const match = matches.length === 1 ? matches[0] : undefined
      if (match?.cwd) resolved.push(reportProjectKey(match))
      else ambiguous = true
    }
    if (ambiguous) {
      projectModalOpen.value = true
      message.warning(t('codexReport.selectProjectPaths'))
      return
    }
    selectedProjects.value = resolved
  })
})

function reloadReport() {
  projectsLoaded.value = false
  availableProjects.value = []
  projectWarnings.value = []
  if (projectModalOpen.value) void fetchProjects()
  void loadSessions()
}

function openProjectFilter() {
  projectModalOpen.value = true
  if (!projectsLoaded.value) void fetchProjects()
}

async function fetchProjects() {
  if (projectsLoading.value) return
  projectsLoading.value = true
  projectLoadFailed = false
  try {
    availableProjects.value = await loadCodexProjects(warnings => { projectWarnings.value = warnings })
    projectsLoaded.value = true
  } catch (error) {
    projectLoadFailed = true
    if (!disposed) message.error(t('codexReport.loadFailed'))
    console.error('Failed to load projects:', error)
  } finally {
    projectsLoading.value = false
  }
}

onUnmounted(() => {
  clearTimeout(loadTimer)
  ++loadSequence
  disposed = true
  cancelFullCopy?.()
})

async function loadSessions() {
  clearTimeout(loadTimer)
  if (!dateRange.value) {
    message.warning(t('codexReport.selectDateRange'))
    return
  }
  const request = ++loadSequence
  loading.value = true
  try {
    const provider = selectedProvider.value
    const providers = provider === 'all'
      ? ['codex', 'claude', 'antigravity', 'opencode']
      : [provider]

    const startDate = new Date(dateRange.value[0])
    const endDate = new Date(dateRange.value[1])
    if (
      endDate.getHours() === 0 &&
      endDate.getMinutes() === 0 &&
      endDate.getSeconds() === 0 &&
      endDate.getMilliseconds() === 0
    ) {
      endDate.setHours(23, 59, 59, 999)
    }

    const loadedSessions = await loadCodexReportSessions({
      from: startDate.toISOString(),
      to: endDate.toISOString(),
      providers,
    }, warnings => { if (request === loadSequence) sessionWarnings.value = warnings })
    if (request !== loadSequence) return
    const range: DateRange = [startDate.getTime(), endDate.getTime()]
    if (loadedReport.value?.range[0] !== range[0] || loadedReport.value?.range[1] !== range[1]) {
      selectedMonth.value = undefined
    }
    loadedReport.value = { range, provider, sessions: loadedSessions }
    includedIds.value = loadedSessions
      .filter(session => !autoExcludeInvalid.value || hasWorkContent(session))
      .map(sessionSelectionKey)
    sessionView.value = 'all'
  } catch {
    if (request !== loadSequence) return
    loadedReport.value = null
    includedIds.value = []
    message.error(t('codexReport.loadFailed'))
  } finally {
    if (request === loadSequence) loading.value = false
  }
}

function generateWorkRecord() {
  drafts.delete(draftKey.value)
  warnedDraftKey = undefined
}

async function copyFullReport() {
  const range = loadedReport.value?.range
  if (!range || !includedSessions.value.length || loading.value || copyingFullReport.value) return

  const request: FullReportCopyRequest = {
    range,
    sessions: includedSessions.value,
    outputLanguage: outputLanguage.value,
    prompt: t('codexReport.workOutcomesPrompt', {}, { locale: outputLanguage.value }),
  }
  copyingFullReport.value = true
  let worker: Worker | undefined
  let cancelled = false
  try {
    const reportWorker = new Worker(new URL('./work-record.worker.ts', import.meta.url), { type: 'module' })
    worker = reportWorker
    const result = new Promise<string>((resolve, reject) => {
      cancelFullCopy = () => {
        cancelled = true
        reject(new Error('Report view closed'))
      }
      reportWorker.onmessage = (event: MessageEvent<string>) => resolve(event.data)
      reportWorker.onerror = event => reject(event.error ?? new Error(event.message))
      reportWorker.onmessageerror = () => reject(new Error(t('codexReport.fullReportGenerationFailed')))
      reportWorker.postMessage(request)
    })

    if (typeof ClipboardItem === 'function' && navigator.clipboard.write) {
      const text = result.then(content => new Blob([content], { type: 'text/plain' }))
      await Promise.all([text, navigator.clipboard.write([new ClipboardItem({ 'text/plain': text })])])
    } else {
      await navigator.clipboard.writeText(await result)
    }
    if (!disposed && !cancelled) message.success(t('codexReport.fullReportCopied'))
  } catch {
    if (!disposed && !cancelled) message.error(t('codexReport.copyRetry'))
  } finally {
    worker?.terminate()
    cancelFullCopy = undefined
    copyingFullReport.value = false
  }
}

function readSavedProjects(): string[] | null {
  try {
    const raw = localStorage.getItem(SELECTED_PROJECTS_KEY)
    if (raw === null) return null
    const parsed = JSON.parse(raw)
    const versioned = parsed?.version === 2 || parsed?.version === 3
    const values: unknown = versioned ? parsed.projects : parsed
    if (versioned && values === null) return null
    if (Array.isArray(values) && values.every(item => typeof item === 'string' && item.length > 0)) {
      if (parsed?.version === 3) return values
      // A legacy empty array meant all, but an explicit v2 empty array meant none.
      if (!values.length && !versioned) return null
      if (values.length) legacyNames = values
      return []
    }
  } catch {
    // A damaged preference must never broaden a report to all projects.
  }
  invalidSelection = true
  return []
}
</script>

<style scoped lang="scss">
.report-warning {
  color: var(--lumina-text-secondary);
  font-size: 12px;
  max-height: 100px;
  overflow: auto;
  padding: 8px 12px;
}

.codex-report-page {
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 8px;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  padding: 8px 12px;
}

.toolbar-tags {
  align-items: center;
  display: flex;
  gap: 6px;
  margin-left: 4px;
}

.spin-anim {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

.workspace-shell {
  display: flex;
  flex: 1;
  gap: 10px;
  min-height: 0;
  overflow: hidden;
}
</style>
