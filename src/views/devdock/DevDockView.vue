<template>
  <div class="devdock-page">
    <WorkbenchTopbar>
      <WorkbenchIdentity :label="t('devdock.overview.eyebrow')" :value="t('devdock.overview.title')" />
      <div class="toolbar-tags" :aria-label="t('devdock.projects.summary', { count: projects.length, scanned: scannedCount })">
        <WorkbenchTag :label="t('devdock.projects.totalLabel')" :value="projects.length" />
        <WorkbenchTag v-if="scannedCount !== projects.length" :label="t('devdock.projects.scannedLabel')" :value="scannedCount" tone="primary" />
        <WorkbenchTag v-if="runningProcessCount" :label="t('devdock.processes.running')" :value="runningProcessCount" tone="success" />
      </div>

      <template #actions>
        <WorkbenchButton
          :aria-pressed="portModalOpen"
          @click="openPortModal()"
        >
          {{ t('devdock.actions.portInspector') }}
        </WorkbenchButton>
        <WorkbenchButton
          :aria-pressed="processInspectorOpen"
          @click="processInspectorOpen = !processInspectorOpen"
        >
          {{ processInspectorOpen ? t('devdock.actions.hideProcesses') : t('devdock.actions.showProcesses') }}
        </WorkbenchButton>
        <WorkbenchButton :disabled="!projects.length || loadingAll" @click="scanAllProjects">
          {{ scanProgressLabel }}
        </WorkbenchButton>
        <WorkbenchButton variant="primary" @click="handleAddProject">
          {{ t('devdock.actions.addProject') }}
        </WorkbenchButton>
      </template>
    </WorkbenchTopbar>

    <section class="devdock-shell" :class="{ 'inspector-open': processInspectorOpen }">
      <DevDockProjectList
        v-model:pin-editing="pinEditing"
        v-model:script-search="scriptSearch"
        class="source-list"
        :displayed-scripts="displayedScripts"
        :editing-alias-path="editingAliasPath"
        :filtered-scripts="filteredScripts"
        :has-projects="Boolean(projects.length)"
        :hidden-script-count="hiddenScriptCount"
        :is-project-commands-expanded="isProjectCommandsExpanded"
        :is-script-pinned="isScriptPinned"
        :is-script-running="isScriptRunning"
        :is-script-starting="isScriptStarting"
        :projects="visibleProjects"
        :recent-count="runHistory.length"
        :script-action-label="scriptActionLabel"
        :script-sort="scriptSort"
        :set-alias-input-ref="setAliasInputRef"
        @add-project="handleAddProject"
        @cancel-edit-alias="cancelEditAlias"
        @configure-commands="openCommandConfig"
        @dismiss-project-error="dismissProjectError"
        @finish-edit-alias="finishEditAlias"
        @open-recent="openRecentDrawer"
        @remove-project="removeProject"
        @rename-project="renameProject"
        @scan-project="project => scanProject(project, { touch: true })"
        @start-edit-alias="startEditAlias"
        @toggle-pinned-script="togglePinnedScript"
        @toggle-project-commands="toggleProjectCommands"
        @toggle-script="toggleScript"
        @update:script-sort="setScriptSort"
      />

      <DevDockProcessPanel
        v-if="processInspectorOpen"
        :is-busy="isProcessBusy"
        :process-status-label="processStatusLabel"
        :process-url="processUrl"
        :processes="processes"
        @copy-url="copyProcessUrl"
        @open-logs="openProcessLogs"
        @open-url="openProcessUrl"
        @restart="restartProcess"
        @stop="stopProcess"
        @dismiss="dismissProcess"
        @clear-completed="handleClearCompletedProcesses"
        @open-port-inspector="openPortModal"
        @close="processInspectorOpen = false"
      />
    </section>

    <DevDockRecentDrawer
      :history="runHistory"
      :is-running="isHistoryItemRunning"
      :show="recentDrawerOpen"
      @close="recentDrawerOpen = false"
      @start-command="startHistoryCommand"
      @clear-history="handleClearRunHistory"
    />

    <DevDockCommandConfigDrawer
      :candidates="configProject?.manifest?.candidates ?? []"
      :project-commands="configProject?.manifest?.commands ?? []"
      :project-path="configProject?.path ?? ''"
      :show="Boolean(configProject)"
      @close="configProject = null"
      @saved="handleConfigSaved"
    />

    <DevDockLogModal :logs="processLogs" :show="logModalOpen" @close="closeProcessLogs" />

    <DevDockPortModal
      v-model:show="portModalOpen"
      :active-ports="allActivePorts"
      :initial-port="selectedPortForInspection"
      @close="portModalOpen = false"
      @process-killed="handleProcessKilled"
    />
  </div>
</template>

<script setup lang="ts">
import { projectPathKey as normalizePath } from '@/utils/project-path'
import { useVisiblePolling } from '@/composables/useVisiblePolling'
import { computed, nextTick, onActivated, onMounted, reactive, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { useDialog, useMessage } from 'naive-ui'
import { useLocale } from '@/composables/useLocale'
import WorkbenchButton from '@/components/workbench/WorkbenchButton.vue'
import WorkbenchIdentity from '@/components/workbench/WorkbenchIdentity.vue'
import WorkbenchTag from '@/components/workbench/WorkbenchTag.vue'
import WorkbenchTopbar from '@/components/workbench/WorkbenchTopbar.vue'
import { reportError } from '@/services/app-error-service'
import {
  listProjectProcesses,
  loadProjectManifest,
  loadProjectProcessLogs,
  openProjectUrl,
  restartProjectProcess,
  startProjectCommand as invokeStartProjectCommand,
  stopProjectProcess,
  loadDevDockProjects,
  saveDevDockProject,
  removeDevDockProject as invokeRemoveDevDockProject,
  loadDevDockRunHistory,
  clearDevDockRunHistory,
  type ProjectProcessLogs,
  type ProjectProcessSnapshot,
  type ProjectCommand,
  type DevDockRunHistoryRecord,
} from '@/services/project/project-service'
import DevDockLogModal from './components/DevDockLogModal.vue'
import DevDockPortModal from './components/DevDockPortModal.vue'
import DevDockCommandConfigDrawer from './components/DevDockCommandConfigDrawer.vue'
import DevDockProcessPanel from './components/DevDockProcessPanel.vue'
import DevDockProjectList from './components/DevDockProjectList.vue'
import DevDockRecentDrawer from './components/DevDockRecentDrawer.vue'
import type { DevDockProject, ScriptSort, StoredProject } from './types'

const DEVDOCK_PROJECTS_STORAGE_KEY = 'lumina.devdock.projects.v2'
const DEVDOC_PINNED_SCRIPTS_STORAGE_KEY = 'lumina.devdock.pinnedCommands.v1'
const DEVDOC_SCRIPT_SORT_STORAGE_KEY = 'lumina.devdock.commandSort.v2'
const LEGACY_PINNED_SCRIPTS_STORAGE_KEY = 'lumina.devdock.pinnedScripts'
const SCRIPT_PRIORITY = ['dev', 'serve', 'start', 'tauri:dev', 'preview', 'build', 'test', 'lint']

interface ProjectScriptView {
  displayed: ProjectCommand[]
  filtered: ProjectCommand[]
  hiddenCount: number
}

const { t, locale } = useLocale()

function projectIssue(detail: string) {
  if (detail.includes('PROJECT_CONFIG_CHANGED')) return t('devdock.processes.rerunChanged')
  if (locale.value !== 'en-US' || !/\p{Script=Han}/u.test(detail)) return detail
  const code = detail.match(/^[A-Z][A-Z_]+(?=:)/)?.[0]
  return [code, t('devdock.processes.operationFailed')].filter(Boolean).join(' · ')
}
const message = useMessage()
const dialog = useDialog()
const projects = ref<DevDockProject[]>([])
const pinnedScripts = ref(new Set<string>())
const expandedCommandProjects = reactive(new Set<string>())
const runHistory = ref<DevDockRunHistoryRecord[]>([])
const recentDrawerOpen = ref(false)
const processes = ref<ProjectProcessSnapshot[]>([])
const dismissedProcessIds = reactive(new Set<string>())
const processBusy = reactive(new Set<string>())
const startingScripts = reactive(new Set<string>())
const processLogs = ref<ProjectProcessLogs | null>(null)
const logModalOpen = ref(false)
const editingAliasPath = ref<string | null>(null)
const aliasInputRefs = new Map<string, HTMLInputElement>()
const aliasOriginalNames = new Map<string, string>()
const scriptSearch = ref('')
const scriptSort = ref<ScriptSort>(loadScriptSort())
const pinEditing = ref(false)
const processInspectorOpen = ref(false)
const portModalOpen = ref(false)
const selectedPortForInspection = ref<number | null>(null)
const configProject = ref<DevDockProject | null>(null)

const allActivePorts = computed(() => processes.value.flatMap(p => p.ports || []))

function openPortModal(port?: number) {
  selectedPortForInspection.value = port ?? null
  portModalOpen.value = true
}

function handleProcessKilled() {
  refreshProcesses()
}
let isFirstMount = true
const logProcessId = ref('')
let refreshingProcesses = false
let refreshingLogs = false
const loadingAll = computed(() => projects.value.some(project => project.loading))
const scannedCount = computed(() => projects.value.filter(project => Boolean(project.scanned)).length)
const scanProgressLabel = computed(() => {
  if (!loadingAll.value) return t('devdock.actions.scanAll')
  return t('devdock.actions.scanningWithProgress', { scanned: scannedCount.value, total: projects.value.length })
})
const runningProcessCount = computed(() => processes.value.filter(process => process.status.state === 'running').length)
const sortedProjects = computed(() => [...projects.value].sort((left, right) => right.openedAt - left.openedAt))
const scriptViews = computed(() => {
  const views = new Map<string, ProjectScriptView>()
  for (const project of projects.value) {
    const filtered = getSortedProjectScripts(project)
    const displayed = getDisplayedProjectScripts(project, filtered)
    views.set(normalizePath(project.path), {
      displayed,
      filtered,
      hiddenCount: Math.max(0, filtered.length - displayed.length),
    })
  }
  return views
})
const visibleProjects = computed(() => {
  if (!scriptSearch.value) return sortedProjects.value
  return sortedProjects.value.filter(project => filteredScripts(project).length > 0)
})

let lastScannedAt = 0

onMounted(async () => {
  pinnedScripts.value = loadPinnedScripts()
  await initStoredProjects()
  void scanAllProjects()
  void refreshProcesses()
  void refreshRunHistory()
})

onActivated(() => {
  if (isFirstMount) {
    isFirstMount = false
    return
  }
  // Only rescan if projects are not yet scanned or if 60s has elapsed since last scan
  const needsRescan = projects.value.some(p => !p.scanned) || Date.now() - lastScannedAt > 60_000
  if (needsRescan) {
    void scanAllProjects()
  }
  void refreshProcesses()
  void refreshRunHistory()
})

async function handleAddProject() {
  const selected = await open({
    directory: true,
    multiple: false,
    title: t('devdock.actions.addProject'),
  })

  if (typeof selected !== 'string') return
  const manifest = await loadProjectManifest(selected).catch(() => null)
  const selectedPath = manifest?.projectPath || selected
  const normalized = normalizePath(selectedPath)
  const existing = projects.value.find(project => normalizePath(project.path) === normalized)
  if (existing) {
    await scanProject(existing, { touch: true })
    return
  }

  const project = reactive<DevDockProject>({
    path: selectedPath,
    name: getProjectDisplayName(selectedPath),
    loading: true,
    error: '',
    manifest: null,
    openedAt: Date.now(),
    scanned: false,
  })
  projects.value = [project, ...projects.value]

  let persisted = false
  try {
    await saveDevDockProject({
      path: project.path,
      name: project.name,
      isPinned: false,
      sortOrder: 0,
      createdAt: Date.now(),
      openedAt: project.openedAt,
    })
    persisted = true
    if (manifest) {
      project.manifest = manifest
      project.error = manifest.configError || ''
      project.scanned = true
      project.loading = false
    } else await scanProject(project, { touch: true })
    if (project.manifest?.name) {
      project.name = project.manifest.name
      void saveDevDockProject({
        path: project.path,
        name: project.name,
        isPinned: false,
        sortOrder: 0,
        createdAt: Date.now(),
        openedAt: project.openedAt,
      })
    }
    message.success(t('devdock.project.addSuccess', { name: project.name }))
  } catch (err) {
    if (!persisted) {
      projects.value = projects.value.filter(item => normalizePath(item.path) !== normalized)
    }
    const rawMsg = err instanceof Error ? err.message : String(err)
    const cleanMsg = rawMsg.replace(/^加载项目配置任务异常:\s*/, '')
    message.error(projectIssue(reportError('devdock.add-project', cleanMsg)), { duration: 6000 })
  }
}

function openCommandConfig(project: DevDockProject) {
  configProject.value = project
}

async function handleConfigSaved() {
  const project = configProject.value
  if (!project) return
  await scanProject(project, { touch: true })
  configProject.value = null
}

async function scanAllProjects() {
  lastScannedAt = Date.now()
  await runWithConcurrency(projects.value, 3, project => scanProject(project))
}

async function scanProject(project: DevDockProject, options: { touch?: boolean } = {}) {
  if (options.touch) {
    void touchProject(project)
  }
  project.loading = true
  project.error = ''
  try {
    project.manifest = await loadProjectManifest(project.path)
    project.error = project.manifest.configError || ''
  } catch (err) {
    project.manifest = null
    const rawMsg = err instanceof Error ? err.message : String(err)
    project.error = projectIssue(rawMsg.replace(/^加载项目配置任务异常:\s*/, ''))
  } finally {
    project.loading = false
    project.scanned = true
  }
}

function renameProject(path: string, name: string) {
  const normalized = normalizePath(path)
  const project = projects.value.find(project => normalizePath(project.path) === normalized)
  if (project) {
    project.name = name
  }
}

async function normalizeProjectAlias(project: DevDockProject) {
  project.name = project.name.trim() || project.manifest?.name || getProjectDisplayName(project.path)
  await saveDevDockProject({
    path: project.path,
    name: project.name,
    isPinned: false,
    sortOrder: 0,
    createdAt: Date.now(),
    openedAt: project.openedAt,
  })
}

function setAliasInputRef(el: HTMLInputElement | null, path: string) {
  if (el) {
    aliasInputRefs.set(path, el)
  } else {
    aliasInputRefs.delete(path)
  }
}

function startEditAlias(path: string) {
  const project = projects.value.find(item => normalizePath(item.path) === normalizePath(path))
  if (project) aliasOriginalNames.set(normalizePath(path), project.name)
  editingAliasPath.value = path
  nextTick(() => {
    const input = aliasInputRefs.get(path)
    if (input) {
      input.focus()
      input.select()
    }
  })
}

async function finishEditAlias(project: DevDockProject) {
  const key = normalizePath(project.path)
  editingAliasPath.value = null
  try {
    await normalizeProjectAlias(project)
    aliasOriginalNames.delete(key)
  } catch (err) {
    const originalName = aliasOriginalNames.get(key)
    if (originalName !== undefined) project.name = originalName
    aliasOriginalNames.delete(key)
    message.error(projectIssue(reportError('devdock.rename-project', err)))
  }
}

function cancelEditAlias() {
  const path = editingAliasPath.value
  if (path) {
    const key = normalizePath(path)
    const project = projects.value.find(item => normalizePath(item.path) === key)
    const originalName = aliasOriginalNames.get(key)
    if (project && originalName !== undefined) project.name = originalName
    aliasOriginalNames.delete(key)
  }
  editingAliasPath.value = null
}

function dismissProjectError(project: DevDockProject) {
  project.error = ''
}

async function removeProject(path: string) {
  const normalized = normalizePath(path)
  const previous = [...projects.value]
  projects.value = projects.value.filter(project => normalizePath(project.path) !== normalized)
  try {
    await invokeRemoveDevDockProject(path)
  } catch (err) {
    projects.value = previous
    message.error(projectIssue(reportError('devdock.remove-project', err)))
  }
}

async function initStoredProjects() {
  // 1. 优先从 SQLite 加载已有项目
  try {
    const records = await loadDevDockProjects()
    projects.value = records.map(record => ({
      path: record.path,
      name: record.name || getProjectDisplayName(record.path),
      loading: false,
      error: '',
      manifest: null,
      openedAt: record.openedAt,
      scanned: false,
    }))
  } catch (err) {
    reportError('devdock.init-stored-projects', err)
    projects.value = []
  }

  // 2. 独立执行旧 localStorage 数据平滑迁移（即使解析失败也不影响已有项目）
  try {
    const raw = localStorage.getItem(DEVDOCK_PROJECTS_STORAGE_KEY)
    if (raw) {
      const parsed = JSON.parse(raw) as StoredProject[]
      if (Array.isArray(parsed) && parsed.length) {
        for (const item of parsed) {
          if (item && item.path) {
            await saveDevDockProject({
              path: item.path,
              name: item.name || getProjectDisplayName(item.path),
              isPinned: false,
              sortOrder: 0,
              createdAt: Date.now(),
              openedAt: typeof item.openedAt === 'number' ? item.openedAt : Date.now(),
            })
          }
        }
        const refreshed = await loadDevDockProjects()
        projects.value = refreshed.map(record => ({
          path: record.path,
          name: record.name || getProjectDisplayName(record.path),
          loading: false,
          error: '',
          manifest: null,
          openedAt: record.openedAt,
          scanned: false,
        }))
      }
      localStorage.removeItem(DEVDOCK_PROJECTS_STORAGE_KEY)
    }
  } catch (migrateErr) {
    reportError('devdock.migrate-legacy-projects', migrateErr)
  }
}

async function touchProject(project: DevDockProject) {
  project.openedAt = Date.now()
  try {
    await saveDevDockProject({
      path: project.path,
      name: project.name,
      isPinned: false,
      sortOrder: 0,
      createdAt: Date.now(),
      openedAt: project.openedAt,
    })
  } catch (err) {
    reportError('devdock.touch-project', err)
  }
}

function filteredScripts(project: DevDockProject) {
  return getProjectScriptView(project).filtered
}

function displayedScripts(project: DevDockProject) {
  return getProjectScriptView(project).displayed
}

function hiddenScriptCount(project: DevDockProject) {
  return getProjectScriptView(project).hiddenCount
}

function getProjectScriptView(project: DevDockProject): ProjectScriptView {
  return scriptViews.value.get(normalizePath(project.path)) ?? {
    displayed: [],
    filtered: [],
    hiddenCount: 0,
  }
}

function getSortedProjectScripts(project: DevDockProject) {
  const search = scriptSearch.value.toLocaleLowerCase()
  const scripts = (project.manifest?.commands ?? []).filter(command => !search || command.name.toLocaleLowerCase().includes(search))
  return [...scripts].sort((left, right) => {
    if (scriptSort.value === 'recent') {
      const recentDifference = getScriptLastUsed(project.path, right.id) - getScriptLastUsed(project.path, left.id)
      if (recentDifference) return recentDifference
    }

    const defaultId = project.manifest?.defaultCommandId
    const leftDefault = left.id === defaultId
    const rightDefault = right.id === defaultId
    if (leftDefault !== rightDefault) return leftDefault ? -1 : 1

    const leftPinned = isScriptPinned(project.path, left.id)
    const rightPinned = isScriptPinned(project.path, right.id)
    if (leftPinned !== rightPinned) return leftPinned ? -1 : 1

    if (scriptSort.value === 'priority') {
      const leftPriority = getScriptPriority(left.name)
      const rightPriority = getScriptPriority(right.name)
      if (leftPriority !== rightPriority) return leftPriority - rightPriority
    }

    return left.name.localeCompare(right.name)
  })
}

function getDisplayedProjectScripts(project: DevDockProject, scripts: ProjectCommand[]) {
  if (scriptSearch.value || expandedCommandProjects.has(project.path)) return scripts

  const pinned = scripts.filter(command => isScriptPinned(project.path, command.id))
  const suggested = scripts.filter(command => !isScriptPinned(project.path, command.id)).slice(0, 4)
  return [...pinned, ...suggested]
}

function toggleProjectCommands(path: string) {
  if (expandedCommandProjects.has(path)) {
    expandedCommandProjects.delete(path)
  } else {
    expandedCommandProjects.add(path)
  }
}

function isProjectCommandsExpanded(path: string) {
  return expandedCommandProjects.has(path)
}

function loadScriptSort(): ScriptSort {
  const saved = localStorage.getItem(DEVDOC_SCRIPT_SORT_STORAGE_KEY)
  return saved === 'name' || saved === 'priority' ? saved : 'recent'
}

function setScriptSort(value: ScriptSort) {
  scriptSort.value = value
  persistScriptSort()
}

function persistScriptSort() {
  localStorage.setItem(DEVDOC_SCRIPT_SORT_STORAGE_KEY, scriptSort.value)
}

function getScriptLastUsed(projectPath: string, commandId: string) {
  return runHistory.value.find(record => normalizePath(record.projectPath) === normalizePath(projectPath) && record.commandId === commandId)?.startedAt ?? 0
}

function getScriptPriority(name: string) {
  const index = SCRIPT_PRIORITY.indexOf(name)
  return index === -1 ? SCRIPT_PRIORITY.length : index
}

function getScriptKey(projectPath: string, scriptName: string) {
  return `${normalizePath(projectPath)}::${scriptName}`
}

function isScriptPinned(projectPath: string, scriptName: string) {
  return pinnedScripts.value.has(getScriptKey(projectPath, scriptName))
}

function togglePinnedScript(projectPath: string, scriptName: string) {
  const next = new Set(pinnedScripts.value)
  const key = getScriptKey(projectPath, scriptName)
  if (next.has(key)) {
    next.delete(key)
  } else {
    next.add(key)
  }
  pinnedScripts.value = next
  localStorage.setItem(DEVDOC_PINNED_SCRIPTS_STORAGE_KEY, JSON.stringify([...next]))
}

function loadPinnedScripts() {
  try {
    const raw = localStorage.getItem(DEVDOC_PINNED_SCRIPTS_STORAGE_KEY)
    if (raw) return new Set<string>(JSON.parse(raw))
    const legacyRaw = localStorage.getItem(LEGACY_PINNED_SCRIPTS_STORAGE_KEY)
    const migrated = (legacyRaw ? (JSON.parse(legacyRaw) as string[]) : []).map(key => {
      const separator = key.lastIndexOf('::')
      return separator < 0 ? key : `${key.slice(0, separator + 2)}package:${key.slice(separator + 2)}`
    })
    if (migrated.length) localStorage.setItem(DEVDOC_PINNED_SCRIPTS_STORAGE_KEY, JSON.stringify(migrated))
    return new Set<string>(migrated)
  } catch (err) {
    reportError('devdock.load-pinned-scripts', err)
    return new Set<string>()
  }
}

async function startScript(project: DevDockProject, command: ProjectCommand) {
  void touchProject(project)
  await startProjectCommand({
    projectPath: project.path,
    commandId: command.id,
  })
}

async function toggleScript(project: DevDockProject, command: ProjectCommand) {
  const process = findRunningScript(project.path, command.id)
  if (process) {
    await stopProcess(process.id)
    return
  }
  await startScript(project, command)
}

function openRecentDrawer() {
  recentDrawerOpen.value = true
  void refreshRunHistory()
}

async function startProjectCommand(command: {
  expectedRevision?: string
  projectPath: string
  commandId: string
}) {
  const key = getScriptKey(command.projectPath, command.commandId)
  if (startingScripts.has(key)) return
  startingScripts.add(key)
  try {
    const process = await invokeStartProjectCommand(command)
    updateProcess(process)
    processInspectorOpen.value = true
  } catch (err) {
    const detail = reportError('devdock.start', err)
    message.error(projectIssue(detail), { duration: 8000 })
  } finally {
    startingScripts.delete(key)
    await refreshProcesses()
    void refreshRunHistory()
  }
}

async function refreshProcesses() {
  if (refreshingProcesses) return
  refreshingProcesses = true
  try {
    const list = await listProjectProcesses()
    processes.value = list.filter(p => !dismissedProcessIds.has(p.id))
  } catch (err) {
    reportError('devdock.refresh-processes', err)
  } finally { refreshingProcesses = false }
}

useVisiblePolling(refreshProcesses, 5000)
useVisiblePolling(() => refreshProcessLogs(logProcessId.value), 1000, () => logModalOpen.value && Boolean(logProcessId.value), false)

async function stopProcess(processId: string) {
  if (processBusy.has(processId)) return
  processBusy.add(processId)
  try {
    await stopProjectProcess(processId)
  } catch (err) {
    message.error(projectIssue(reportError('devdock.stop', err)), { duration: 8000 })
  } finally {
    processBusy.delete(processId)
    await refreshProcesses()
    void refreshRunHistory()
  }
}

async function restartProcess(processId: string) {
  if (processBusy.has(processId)) return
  processBusy.add(processId)
  try {
    updateProcess(await restartProjectProcess(processId))
  } catch (err) {
    message.error(projectIssue(reportError('devdock.restart', err)), { duration: 8000 })
  } finally {
    processBusy.delete(processId)
    await refreshProcesses()
    void refreshRunHistory()
  }
}

function dismissProcess(processId: string) {
  dismissedProcessIds.add(processId)
  processes.value = processes.value.filter(p => p.id !== processId)
}

function handleClearCompletedProcesses() {
  const completed = processes.value.filter(p => p.status.state !== 'running' && p.status.state !== 'starting')
  if (!completed.length) return
  for (const p of completed) {
    dismissedProcessIds.add(p.id)
  }
  processes.value = processes.value.filter(p => p.status.state === 'running' || p.status.state === 'starting')
  message.success(t('devdock.processes.clearCompletedSuccess'))
}

async function openProcessLogs(processId: string) {
  try {
    processLogs.value = await loadProjectProcessLogs(processId)
    logModalOpen.value = true
    logProcessId.value = processId
  } catch (err) {
    message.error(projectIssue(reportError('devdock.open-logs', err)))
  }
}

function closeProcessLogs() {
  logModalOpen.value = false
  logProcessId.value = ''
}

async function refreshProcessLogs(processId: string) {
  if (refreshingLogs) return
  refreshingLogs = true
  try {
    const previous = processLogs.value
    const updated = await loadProjectProcessLogs(processId, previous ?? undefined)
    if (logProcessId.value !== processId) return
    if (previous?.process.id === processId && previous.revision === updated.revision) previous.process = updated.process
    else processLogs.value = updated
    updateProcess(updated.process)
  } catch (err) {
    reportError('devdock.poll-logs', err)
    logProcessId.value = ''
  } finally { refreshingLogs = false }
}

function updateProcess(process: ProjectProcessSnapshot) {
  dismissedProcessIds.delete(process.id)
  const commandId = process.commandId || process.scriptName
  processes.value = [
    process,
    ...processes.value.filter(item =>
      item.id !== process.id && (
        normalizePath(item.projectPath) !== normalizePath(process.projectPath) ||
        (item.commandId || item.scriptName) !== commandId
      )
    ),
  ].sort((left, right) => right.startedAt - left.startedAt)
}

function isScriptStarting(projectPath: string, scriptName: string) {
  return startingScripts.has(getScriptKey(projectPath, scriptName))
}

function isScriptRunning(projectPath: string, scriptName: string) {
  return Boolean(findRunningScript(projectPath, scriptName))
}

function findRunningScript(projectPath: string, scriptName: string) {
  const normalized = normalizePath(projectPath)
  return processes.value.find(
    process => normalizePath(process.projectPath) === normalized && (process.commandId || process.scriptName) === scriptName && process.status.state === 'running',
  )
}

async function refreshRunHistory() {
  try {
    runHistory.value = await loadDevDockRunHistory()
  } catch (err) {
    reportError('devdock.load-history', err)
  }
}

function isHistoryItemRunning(item: DevDockRunHistoryRecord) {
  return isScriptRunning(item.projectPath, item.commandId)
}

let reviewSequence = 0

async function startHistoryCommand(item: DevDockRunHistoryRecord) {
  const sequence = ++reviewSequence
  const { projectPath, commandId } = item
  try {
    const manifest = await loadProjectManifest(projectPath, commandId)
    if (sequence !== reviewSequence) return
    const current = manifest.commands.find(command => command.id === commandId)
    if (!current?.configRevision) throw new Error('COMMAND_NOT_FOUND')
    const expectedRevision = current.configRevision
    const run = async () => {
      if (sequence !== reviewSequence) return
      ++reviewSequence
      await startProjectCommand({ projectPath, commandId, expectedRevision })
      recentDrawerOpen.value = false
    }
    if (item.configRevision === expectedRevision) return run()
    const unknown = t('devdock.processes.rerunUnknown')
    const previous = [item.executor, item.commandPreview || unknown, item.workingDirectory || unknown].join(' · ')
    const next = [current.executor, current.commandPreview, current.workingDirectory].join(' · ')
    dialog.warning({
      title: t('devdock.processes.rerunReview'),
      content: t('devdock.processes.rerunDiff', { previous, next }),
      positiveText: t('devdock.actions.run'),
      negativeText: t('common.cancel'),
      onPositiveClick: run,
      onNegativeClick: () => { if (sequence === reviewSequence) ++reviewSequence },
    })
  } catch (error) {
    if (sequence !== reviewSequence) return
    reportError('devdock.review', error)
    message.error(t('devdock.processes.rerunUnavailable'))
  }
}

function handleClearRunHistory() {
  if (!runHistory.value.length) return
  dialog.warning({
    title: t('common.confirm') || '确认清空',
    content: t('devdock.processes.clearHistoryConfirm') || '确定要清空全部运行历史记录吗？',
    positiveText: t('common.confirm') || '确定',
    negativeText: t('common.cancel') || '取消',
    onPositiveClick: async () => {
      try {
        await clearDevDockRunHistory()
        await refreshRunHistory()
        message.success(t('devdock.processes.clearHistorySuccess') || '运行历史已清空')
      } catch (err) {
        message.error(projectIssue(reportError('devdock.clear-history', err)))
      }
    },
  })
}

function scriptActionLabel(projectPath: string, scriptName: string) {
  if (isScriptStarting(projectPath, scriptName)) return t('devdock.actions.starting')
  if (isScriptRunning(projectPath, scriptName)) return t('devdock.actions.stop')
  const hasCompletedRun = processes.value.some(process => normalizePath(process.projectPath) === normalizePath(projectPath) && process.commandId === scriptName)
  return hasCompletedRun ? t('devdock.actions.rerunTask') : t('devdock.actions.run')
}

function isProcessBusy(processId: string) {
  return processBusy.has(processId)
}

function processStatusLabel(process: ProjectProcessSnapshot) {
  if (process.status.state === 'running') return t('devdock.processes.running')
  if (process.status.state === 'succeeded') return t('devdock.processes.succeeded')
  if (process.status.state === 'failed') return t('devdock.processes.failed', { code: process.status.exitCode ?? '--' })
  if (process.status.state === 'stopped') return t('devdock.processes.stopped')
  if (process.status.state === 'exited') return t('devdock.processes.exited', { code: process.status.exitCode ?? '--' })
  return t('devdock.processes.unknown')
}

function processUrl(process: ProjectProcessSnapshot) {
  const localUrl = process.urls.find(url => /\/\/(localhost|127\.0\.0\.1|0\.0\.0\.0)(?=[:/])/i.test(url))
  return localUrl || process.urls[0] || ''
}

async function openProcessUrl(process: ProjectProcessSnapshot) {
  const url = processUrl(process)
  if (url) {
    await openProjectUrl(url)
  }
}

async function copyProcessUrl(process: ProjectProcessSnapshot) {
  const url = processUrl(process)
  if (!url) return
  await navigator.clipboard.writeText(url)
}

function getProjectDisplayName(path: string) {
  const normalized = path.replace(/\\/g, '/')
  const parts = normalized.split('/').filter(Boolean)
  return parts[parts.length - 1] || path
}


async function runWithConcurrency<T>(items: T[], limit: number, worker: (item: T) => Promise<void>) {
  const pending = [...items]
  const workerCount = Math.min(limit, pending.length)
  await Promise.all(
    Array.from({ length: workerCount }, async () => {
      while (pending.length) {
        const item = pending.shift()
        if (item) {
          await worker(item)
        }
      }
    }),
  )
}
</script>

<style scoped lang="scss">
.devdock-page {
  background: var(--lumina-content-bg);
  color: var(--lumina-text);
  display: flex;
  flex-direction: column;
  gap: 0;
  height: 100%;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
  padding: 0;
}

.toolbar-tags {
  align-items: center;
  display: flex;
  flex: 1;
  gap: 8px;
  min-width: 0;
  overflow: hidden;
}

.devdock-shell {
  display: grid;
  flex: 1;
  grid-template-columns: minmax(0, 1fr);
  min-height: 0;

  &.inspector-open {
    grid-template-columns: minmax(0, 1fr) minmax(340px, 380px);
  }
}

.source-list {
  border-block: 0;
  border-left: 0;
  border-radius: 0;
  box-shadow: none;
}

@media (max-width: 980px) {
  .devdock-shell.inspector-open {
    grid-template-columns: minmax(0, 1fr) minmax(300px, 340px);
  }
}
</style>
