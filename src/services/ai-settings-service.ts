import { invoke } from '@tauri-apps/api/core'
import type { AiModelConfig, AiSettings } from '@/types/ai-settings'

export function modelDestination(model: AiModelConfig, test = false): string | null {
  try {
    const url = new URL(model.baseUrl)
    const local = ['localhost', '[::1]'].includes(url.hostname) || /^127\.\d+\.\d+\.\d+$/.test(url.hostname)
    if ((url.protocol !== 'https:' && !(local && url.protocol === 'http:'))
      || url.username || url.password || url.href.includes('?') || url.href.includes('#')) return null
    const endpoint = model.provider === 'ollama'
      ? test ? 'api/tags' : 'api/generate'
      : test ? 'models' : 'chat/completions'
    url.pathname = url.pathname.replace(/\/+$/, '') + '/' + endpoint
    if (test && url.hostname === 'api.openai.com' && model.provider === 'openai-compatible') {
      url.pathname += '/' + encodeURIComponent(model.model.trim())
    }
    return url.href
  } catch {
    return null
  }
}

export function modelFields({ id, name, provider, baseUrl, model, enabled }: AiModelConfig) {
  return { id, name, provider, baseUrl, model, enabled }
}

export function modelRequest(model: AiModelConfig) {
  return { ...modelFields(model), hasApiKey: !!model.hasApiKey }
}

export async function setModelSecret(model: AiModelConfig, secret: string | null) {
  const { id, provider, baseUrl } = model
  await invoke('set_model_secret', { id, provider, baseUrl, secret })
}

export async function testAiModelConnection(model: AiModelConfig): Promise<string> {
  return invoke<string>('test_ai_model_connection', { model: modelRequest(model) })
}

export async function verifyLegacyAiSettings(settings: AiSettings) {
  return invoke<boolean>('verify_legacy_ai_settings', { settings })
}

interface LoadedAiSettings {
  settings: AiSettings | null
  legacyWarning: boolean
}

export async function loadAiSettingsFile(onLegacyWarning?: () => void): Promise<AiSettings | null> {
  const result = await invoke<LoadedAiSettings | AiSettings | null>('load_ai_settings')
  if (result && 'settings' in result) {
    if (result.legacyWarning) onLegacyWarning?.()
    return result.settings
  }
  return result
}

export async function saveAiSettingsFile(settings: AiSettings, onlyIfEmpty = false): Promise<void> {
  const data = onlyIfEmpty ? settings : { ...settings, models: settings.models.map(modelFields) }
  return invoke<void>('save_ai_settings', { settings: data, onlyIfEmpty })
}
