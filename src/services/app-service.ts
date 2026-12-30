import type { AppLocale } from '@/i18n'
import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'

export async function getApplicationVersion(): Promise<string> {
  return await getVersion()
}

export async function openExternalUrl(url: string): Promise<void> {
  await invoke('open_project_url', { url })
}

export async function setTrayLocale(locale: AppLocale): Promise<void> {
  await invoke('set_tray_locale', { locale })
}
