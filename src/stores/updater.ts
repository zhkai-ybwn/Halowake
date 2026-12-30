import { allowBackgroundRequest } from '@/services/background-network'
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { Channel, invoke } from '@tauri-apps/api/core'
import { check, type Update } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { getApplicationVersion } from '@/services/app-service'

interface ManagedService {
  id: string
  project: string
  command: string
  pid: number
}

interface UpdatePreview {
  rid: number
  services: ManagedService[]
}

type CheckStatus = 'idle' | 'checking' | 'latest' | 'available' | 'noManifest' | 'unsupported' | 'failed' | 'versionUnavailable'

function classifyCheckError(error: unknown): CheckStatus {
  const message = error instanceof Error ? error.message : String(error)
  if (/unsupported (?:os|application architecture)|platforms?.*not found|fallback platforms.*found in the response/i.test(message)) return 'unsupported'
  if (/valid release JSON|\b404\b|no release manifest|error decoding response body/i.test(message)) return 'noManifest'
  return 'failed'
}

export interface CheckUpdateOptions {
  silent?: boolean
  background?: boolean
  openModalIfAvailable?: boolean
}

export const useUpdaterStore = defineStore('updater', () => {
  const checkStatus = ref<CheckStatus>('idle')
  const isChecking = computed(() => checkStatus.value === 'checking')
  const updateAvailable = ref(false)
  const currentVersion = ref('')
  const newVersion = ref('')
  const releaseDate = ref('')
  const releaseNotes = ref('')
  const isDownloading = ref(false)
  const downloadProgress = ref(0)
  const downloadedBytes = ref(0)
  const totalBytes = ref(0)
  const isReadyToRelaunch = ref(false)
  const isInstalling = ref(false)
  const isDiscarding = ref(false)
  const isRelaunching = ref(false)
  const isBusy = computed(() => isDownloading.value || isInstalling.value || isDiscarding.value || isRelaunching.value)
  const preview = ref<UpdatePreview | null>(null)
  const services = computed(() => preview.value?.services ?? [])
  const awaitingConfirmation = computed(() => preview.value !== null)
  const errorMessage = ref<string | null>(null)
  const modalVisible = ref(false)
  const lastCheckTime = ref<Date | null>(null)

  let activeUpdate: Update | null = null

  function finishCheck(status: CheckStatus) {
    checkStatus.value = status
    return status
  }

  async function checkForUpdates(options: CheckUpdateOptions = {}): Promise<CheckStatus> {
    if (isChecking.value) return 'checking'
    if (isBusy.value || awaitingConfirmation.value || isReadyToRelaunch.value
      || (options.background && !allowBackgroundRequest('updates'))) return 'idle'

    checkStatus.value = 'checking'
    errorMessage.value = null
    const previous = activeUpdate
    activeUpdate = null
    updateAvailable.value = false
    newVersion.value = ''
    releaseDate.value = ''
    releaseNotes.value = ''
    currentVersion.value = ''
    try {
      currentVersion.value = (await getApplicationVersion().catch(() => ''))?.trim() || ''
      if (!currentVersion.value) return finishCheck('versionUnavailable')
      const update = await check({ timeout: 15_000 })
      // The plugin returns null only on a successful no-update response.
      if (update === null) {
        lastCheckTime.value = new Date()
        return finishCheck('latest')
      }
      if (!update?.available || !update.version?.trim()) {
        await update?.close().catch(() => {})
        return finishCheck('noManifest')
      }
      activeUpdate = update
      updateAvailable.value = true
      newVersion.value = update.version
      releaseDate.value = update.date || ''
      releaseNotes.value = update.body || ''
      downloadProgress.value = 0
      downloadedBytes.value = 0
      totalBytes.value = 0
      lastCheckTime.value = new Date()
      if (options.openModalIfAvailable !== false) modalVisible.value = true
      return finishCheck('available')
    } catch (error) {
      return finishCheck(classifyCheckError(error))
    } finally {
      if (previous && previous !== activeUpdate) await previous.close().catch(() => {})
    }
  }

  function reportFailure(error: unknown) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }

  async function downloadUpdate() {
    if (!activeUpdate || isChecking.value || isBusy.value || preview.value || isReadyToRelaunch.value) return
    isDownloading.value = true
    errorMessage.value = null
    downloadProgress.value = 0
    downloadedBytes.value = 0
    totalBytes.value = 0
    try {
      const progress = new Channel<{ downloaded: number; total: number | null }>()
      progress.onmessage = event => {
        if (!isDownloading.value) return
        downloadedBytes.value = event.downloaded
        totalBytes.value = event.total ?? 0
        if (totalBytes.value > 0) {
          downloadProgress.value = Math.min(99, Math.round((event.downloaded / totalBytes.value) * 100))
        }
      }
      preview.value = await invoke<UpdatePreview>('download_project_update', { rid: activeUpdate.rid, progress })
      downloadProgress.value = 100
    } catch (error) {
      reportFailure(error)
      throw error
    } finally {
      isDownloading.value = false
    }
  }

  async function installUpdate(saved: boolean) {
    if (!saved || !preview.value || isBusy.value) return
    isInstalling.value = true
    errorMessage.value = null
    try {
      await invoke('install_project_update', {
        rid: preview.value.rid,
        confirmed: services.value.map(s => s.id),
        saved,
      })
      // Windows normally exits from the installer. Other targets may require a restart.
      isReadyToRelaunch.value = true
    } catch (error) {
      reportFailure(error)
      throw error
    } finally {
      preview.value = null
      isInstalling.value = false
    }
  }

  async function relaunchApplication() {
    if (!isReadyToRelaunch.value || isBusy.value) return
    isRelaunching.value = true
    errorMessage.value = null
    try {
      await relaunch()
    } catch (error) {
      reportFailure(error)
      throw error
    } finally {
      isRelaunching.value = false
    }
  }

  function openModal() {
    modalVisible.value = true
  }

  async function closeModal() {
    if (isBusy.value) return
    if (preview.value) {
      isDiscarding.value = true
      try {
        await invoke('discard_project_update', { rid: preview.value.rid })
        preview.value = null
      } catch (error) {
        reportFailure(error)
        return
      } finally {
        isDiscarding.value = false
      }
    }
    modalVisible.value = false
  }

  return {
    isChecking,
    checkStatus,
    updateAvailable,
    currentVersion,
    newVersion,
    releaseDate,
    releaseNotes,
    isDownloading,
    downloadProgress,
    downloadedBytes,
    totalBytes,
    isReadyToRelaunch,
    errorMessage,
    modalVisible,
    lastCheckTime,
    checkForUpdates,
    isBusy,
    isInstalling,
    awaitingConfirmation,
    services,
    downloadUpdate,
    installUpdate,
    relaunchApplication,
    openModal,
    closeModal,
  }
})
