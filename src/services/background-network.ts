import config from '../../src-tauri/tauri.conf.json'
import { SKILLS_REGISTRY_URLS } from '@/config/skills-registry'

const destinations = {
  updates: config.plugins.updater.endpoints,
  registry: SKILLS_REGISTRY_URLS,
}
export type BackgroundTask = keyof typeof destinations

// A destination change invalidates prior consent, including a fallback change.
function key(task: BackgroundTask) {
  return 'lumina.network.v1.' + task
}

export function backgroundHosts(task: BackgroundTask) {
  return destinations[task].map(url => new URL(url).hostname).join(' / ')
}

export function hasConsent(task: BackgroundTask) {
  try {
    return localStorage.getItem(key(task)) === JSON.stringify(destinations[task])
  } catch {
    return false
  }
}

export function allowBackgroundRequest(task: BackgroundTask) {
  return navigator.onLine !== false && hasConsent(task)
}

export function setConsent(task: BackgroundTask, enabled: boolean) {
  if (enabled) localStorage.setItem(key(task), JSON.stringify(destinations[task]))
  else localStorage.removeItem(key(task))
}
