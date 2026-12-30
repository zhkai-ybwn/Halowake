import { onScopeDispose, ref, watch } from 'vue'
import { useLocale } from '@/composables/useLocale'
import {
  buildGitCommitPrompt,
  cancelGitAiAnalysis,
  generateGitAiAnalysisFromPrompt,
  type GitCommitPromptPreview,
} from '@/services/git/git-ai-service'
import { commitGitChanges, type GitCommitResult } from '@/services/git/git-service'
import { modelDestination } from '@/services/ai-settings-service'
import { useAiSettingsStore } from '@/stores/ai-settings'
import {
  loadGitCommitHistory,
  saveGitCommitHistory as invokeSaveGitCommitHistory,
  type GitCommitHistoryRecord,
} from '@/services/git/git-history-service'
import type { GitAssistantFileView } from '@/views/git-assistant/git-assistant.types'
import { getRepoDisplayName } from './utils'

const MAX_COMMIT_MESSAGE_HISTORY = 20

export type CommitMessageHistoryEntry = GitCommitHistoryRecord

export function useGitCommit(
  getDisplayRepoPath: () => string,
  getSnapshot: () => { branch: string } | null,
  getSelectedFileViews: () => GitAssistantFileView[],
  getConflictedFiles: () => GitAssistantFileView[],
  setError: (msg: string) => void,
  startGitCommand: (title: string, phase: string, nextAction?: '' | 'push' | 'pull') => Promise<void>,
  finishGitCommand: (result: GitCommitResult, nextActionLabel?: string) => void,
  failGitCommand: (err: unknown, resultDetail?: string, inferRemoteAction?: boolean) => void,
  loadSnapshotByPath: (path: string) => Promise<void>,
  clearFileSelection: () => void,
  confirmAction: (title: string, content: string, positiveText: string) => Promise<boolean>,
) {
  const { t } = useLocale()
  const aiSettings = useAiSettingsStore()

  const commitTitle = ref('')
  const commitBody = ref('')
  const commitLoading = ref(false)
  const aiLoading = ref(false)
  const promptPreview = ref<GitCommitPromptPreview | null>(null)
  const promptDrawerOpen = ref(false)
  const historyDrawerOpen = ref(false)
  const promptGenerationStep = ref('')
  const sendPreference = 'lumina.git.confirmSendPrompt'
  const autoSendPromptToApi = ref(localStorage.getItem(sendPreference) === 'true')
  watch(autoSendPromptToApi, enabled => {
    localStorage.setItem(sendPreference, String(enabled))
  }, { flush: 'sync' })
  const commitMessageHistory = ref<CommitMessageHistoryEntry[]>([])
  const commitLanguage = ref<'en' | 'zh'>(
    (localStorage.getItem('lumina.commitLanguage') as 'en' | 'zh') || 'en'
  )

  watch(commitLanguage, (val) => {
    localStorage.setItem('lumina.commitLanguage', val)
  })
  let promptProgressTimers: number[] = []
  let historyVersion = 0
  let active: { id: string; sent: boolean; stop: () => void } | undefined

  watch([getDisplayRepoPath, () => getSnapshot()?.branch], () => {
    historyVersion++
    commitMessageHistory.value = []
    promptPreview.value = null
    promptDrawerOpen.value = false
  }, { flush: 'sync' })

  onScopeDispose(() => {
    historyVersion++
    void handleCancelAiAnalysis()
  })

  function createHistoryId() {
    return `commit-message-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
  }

  async function loadCommitMessageHistory() {
    const version = ++historyVersion
    const repo = getDisplayRepoPath()
    try {
      const entries = await loadGitCommitHistory(repo || undefined, MAX_COMMIT_MESSAGE_HISTORY)
      if (historyVersion === version && repo === getDisplayRepoPath()) commitMessageHistory.value = entries
    } catch (err) {
      if (historyVersion !== version || repo !== getDisplayRepoPath()) return
      console.error('Failed to load commit message history from SQLite:', err)
      commitMessageHistory.value = []
    }
  }

  async function saveCommitMessageHistory(source: 'ai' | 'manual', repo = getDisplayRepoPath(), count = getSelectedFileViews().length) {
    const title = commitTitle.value.trim()
    const body = commitBody.value.trim()
    if (!title && !body) return

    const entry: CommitMessageHistoryEntry = {
      id: createHistoryId(),
      repoPath: repo,
      repoName: getRepoDisplayName(repo),
      title,
      body,
      source,
      selectedFileCount: count,
      createdAt: Date.now(),
      expiresAt: null,
    }

    try {
      await invokeSaveGitCommitHistory(entry)
      if (repo === getDisplayRepoPath()) await loadCommitMessageHistory()
    } catch (err) {
      console.error('Failed to save commit message history to SQLite:', err)
    }
  }

  function restoreCommitMessage(entry: CommitMessageHistoryEntry) {
    commitTitle.value = entry.title
    commitBody.value = entry.body
    historyDrawerOpen.value = false
  }

  function startPromptProgress() {
    stopPromptProgress()
    promptGenerationStep.value = t('gitAssistant.ai.progressReading')
    promptProgressTimers = [
      window.setTimeout(() => {
        promptGenerationStep.value = t('gitAssistant.ai.progressCleaning')
      }, 400),
      window.setTimeout(() => {
        promptGenerationStep.value = t('gitAssistant.ai.progressBuilding')
      }, 1200),
    ]
  }

  function setPromptProgressStep(key: string) {
    for (const timer of promptProgressTimers) {
      window.clearTimeout(timer)
    }
    promptProgressTimers = []
    promptGenerationStep.value = t(key)
  }

  function stopPromptProgress() {
    for (const timer of promptProgressTimers) {
      window.clearTimeout(timer)
    }
    promptProgressTimers = []
    promptGenerationStep.value = ''
  }

  async function handleGenerateAiAnalysis() {
    const snapshot = getSnapshot()
    const displayRepoPath = getDisplayRepoPath()
    if (!snapshot || !displayRepoPath) return

    const conflictedFiles = getConflictedFiles()
    if (conflictedFiles.length) {
      setError(t('gitAssistant.conflict.resolveBeforeCommit'))
      return
    }

    const selectedFiles = getSelectedFileViews().map(file => file.path)

    if (!selectedFiles.length) {
      setError(t('gitAssistant.ai.noSelectedFiles'))
      return
    }

    if (active) return
    const getModel = () => aiSettings.getModelForTask('commit-message')
    const chosen = getModel()
    const model = chosen ? { ...chosen } : null
    const send = autoSendPromptToApi.value
    const branch = snapshot.branch
    const language = commitLanguage.value
    const task = { id: createHistoryId(), sent: false, stop: () => {} }
    active = task
    // Synchronous invalidation also catches A → B → A transitions between awaits.
    task.stop = watch([
      getDisplayRepoPath, () => getSnapshot()?.branch,
      () => JSON.stringify(getSelectedFileViews().map(file => [file.raw, file.path, file.originalPath])),
      getModel, commitLanguage, autoSendPromptToApi, commitTitle, commitBody,
    ], () => { void handleCancelAiAnalysis() }, { deep: true, flush: 'sync' })
    aiLoading.value = true
    promptPreview.value = null
    promptDrawerOpen.value = false
    setError('')
    startPromptProgress()

    try {
      const preview = await buildGitCommitPrompt({
        repoPath: displayRepoPath, branch, selectedFiles, language,
      })
      if (active !== task) return
      promptPreview.value = preview
      if (send) {
        if (!model) throw new Error(t('gitAssistant.ai.noModelConfigured'))
        const address = modelDestination(model)
        if (!address) throw new Error(t('settings.aiModels.invalidEndpoint'))
        const summary = t('gitAssistant.ai.sendDetails', {
          address, model: model.model, repo: displayRepoPath, branch, count: selectedFiles.length,
        })
        const consent = await confirmAction(
          t('gitAssistant.ai.sendTitle'),
          [summary, selectedFiles.join('\n'), preview.prompt].join('\n\n'),
          t('gitAssistant.ai.confirmSend'),
        )
        if (active !== task) return
        if (!consent) {
          promptDrawerOpen.value = true
          return
        }
        setPromptProgressStep('gitAssistant.ai.progressCallingApi')
        task.sent = true
        const result = await generateGitAiAnalysisFromPrompt({ requestId: task.id, prompt: preview.prompt, model })
        if (active !== task) return
        task.stop()
        commitTitle.value = result.title
        commitBody.value = result.body
        void saveCommitMessageHistory('ai', displayRepoPath, selectedFiles.length)
      }
      promptDrawerOpen.value = true
    } catch (err) {
      const message = typeof err === 'string' ? err : err instanceof Error ? err.message : ''
      if (active === task && !message.includes('AI_GENERATION_CANCELLED')) {
        setError(message || t('gitAssistant.errorFallback'))
      }
    } finally {
      if (active === task) {
        task.stop()
        active = undefined
        aiLoading.value = false
        stopPromptProgress()
      }
    }
  }

  async function handleCancelAiAnalysis() {
    const task = active
    if (!task) return
    task.stop()
    active = undefined
    aiLoading.value = false
    promptPreview.value = null
    promptDrawerOpen.value = false
    stopPromptProgress()
    if (task.sent) {
      try {
        await cancelGitAiAnalysis(task.id)
      } catch (err) {
        console.error(err)
      }
    }
  }

  async function handleCommit() {
    const displayRepoPath = getDisplayRepoPath()
    if (commitLoading.value || !displayRepoPath || !commitTitle.value.trim()) return

    const conflictedFiles = getConflictedFiles()
    if (conflictedFiles.length) {
      setError(t('gitAssistant.conflict.resolveBeforeCommit'))
      return
    }

    const selectedFiles = getSelectedFileViews().map(file => file.path)

    if (!selectedFiles.length) {
      setError(t('gitAssistant.ai.noSelectedFiles'))
      return
    }

    commitLoading.value = true
    setError('')
    const files = getSelectedFileViews()
    const selection = JSON.stringify(files.map(file => file.raw))
    const confirmedDeletions = files.filter(file => file.type === 'deleted').map(file => file.path)
    try {
      if (confirmedDeletions.length) {
        const confirmed = await confirmAction(
          t('gitAssistant.gitCommand.deleteTitle'),
          t('gitAssistant.gitCommand.deletePrompt', { files: confirmedDeletions.join('\n') }),
          t('gitAssistant.gitCommand.deleteConfirm'),
        )
        if (!confirmed || displayRepoPath !== getDisplayRepoPath()
          || selection !== JSON.stringify(getSelectedFileViews().map(file => file.raw))) return
      }
      saveCommitMessageHistory('manual')
      await startGitCommand(t('gitAssistant.gitCommand.commitTitle'), t('gitAssistant.gitCommand.validatingFiles'), 'push')
      const result = await commitGitChanges({
        repoPath: displayRepoPath,
        title: commitTitle.value,
        body: commitBody.value,
        selectedFiles,
        ...(confirmedDeletions.length ? { confirmedDeletions } : {}),
      })

      if (result.committed) {
        commitTitle.value = ''
        commitBody.value = ''
        clearFileSelection()
      }
      finishGitCommand(result, result.committed ? t('gitAssistant.gitCommand.pushNext') : '')
      void loadSnapshotByPath(displayRepoPath)
    } catch (err) {
      console.error(err)
      // A rejected local commit can include paths such as "publish.ts".
      failGitCommand(err, '', false)
      void loadSnapshotByPath(displayRepoPath)
    } finally {
      commitLoading.value = false
    }
  }

  return {
    commitTitle,
    commitBody,
    commitLoading,
    aiLoading,
    promptPreview,
    promptDrawerOpen,
    historyDrawerOpen,
    promptGenerationStep,
    autoSendPromptToApi,
    commitMessageHistory,
    commitLanguage,
    loadCommitMessageHistory,
    saveCommitMessageHistory,
    restoreCommitMessage,
    handleGenerateAiAnalysis,
    handleCancelAiAnalysis,
    handleCommit,
  }
}
