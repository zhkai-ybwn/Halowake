// This module is used by the local measurement page and the size check, never by the application.
const metrics = ['shellMs', 'devdockMs', 'processMs', 'diagramMs', 'toggleMs']
const sampleCount = 5

export function regressions(baseline, current) {
  const keys = Object.keys(baseline)
  if (!keys.length || keys.length !== Object.keys(current).length) throw Error('Incomplete metrics')
  return keys.filter(key => {
    const values = [baseline[key], current[key]]
    if (!values.every(n => Number.isFinite(n) && n >= 0)) throw Error('Invalid metric: ' + key)
    return current[key] > 0 && current[key] * 10 >= baseline[key] * 11
  })
}

export function summarize(samples) {
  if (samples.length !== sampleCount || !samples[0].environment ||
    samples.some(row => row.environment !== samples[0].environment)) throw Error('需要同一环境的五次有效记录')
  return Object.fromEntries(metrics.map(key => {
    const values = samples.map(row => row[key]).sort((a, b) => a - b)
    if (values.some(n => !Number.isFinite(n) || n <= 0)) throw Error('计时不完整，当前组无效')
    return [key, values[2]]
  }))
}

// Fixed browser-only data for the production bundles. No native bridge or filesystem access.
const file = 'flow-sample.md'
const markdown = ['# Flow sample', '', '```mermaid', 'flowchart TD', 'A[Start] --> B[End]', '```'].join('\n')

export function previewBridge() {
  let id = 0
  return {
    metadata: { currentWindow: { label: 'main' } },
    transformCallback: () => ++id,
    async invoke(command, args = {}) {
      switch (command) {
        case 'plugin:event|listen': return ++id
        case 'plugin:window|is_maximized': return false
        case 'load_devdock_projects':
        case 'load_devdock_run_history':
        case 'list_project_processes':
        case 'list_skill_install_history':
        case 'scan_agent_skills':
        case 'check_agent_skills_updates': return []
        case 'load_ai_settings':
        case 'get_initial_markdown_file':
        case 'load_skill_registry':
        case 'set_tray_locale': return null
        case 'load_storage_settings': return { autoCleanupEnabled: false, retentionDays: 90 }
        case 'run_storage_cleanup': return { performed: false, failures: [] }
        case 'read_markdown_file':
        case 'get_markdown_file_metadata':
          if (args.filePath === file) {
            return { name: file, path: file, size: markdown.length, content: markdown, modifiedAt: 1 }
          }
      }
      throw Error('Not available in the measurement page: ' + command)
    },
  }
}

export function diagramReady(root) {
  const chart = root.querySelector('.md-mermaid-container')
  return Boolean(chart?.querySelector('.md-mermaid-viewport:not([hidden]) svg') &&
    chart.querySelector('button.md-mermaid-view-toggle:not([disabled])') && !chart.querySelector('.md-mermaid-error'))
}

const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
const environment = () => [navigator.userAgent, innerWidth, innerHeight, devicePixelRatio].join('/')
const key = 'halowake.perf.v1'
const labels = { shellMs: '主界面', devdockMs: 'DevDock', processMs: '显示进程响应', diagramMs: '打开流程图', toggleMs: '查看源码响应' }

function button(panel, title, click) {
  const element = document.createElement('button')
  element.textContent = title
  element.style.cssText = 'margin:6px 8px 0 0;padding:5px 10px;border:1px solid;border-radius:5px;cursor:pointer;color:inherit;background:transparent'
  if (click) element.onclick = click
  panel.append(element)
  return element
}

function restart() {
  history.replaceState(null, '', location.pathname)
  location.reload()
}

function record(panel, sample) {
  const entry = document.querySelector('script[type="module"][src]').src
  const group = key + ':' + entry
  const rows = JSON.parse(sessionStorage.getItem(group) || '[]')
  if (rows.length && rows[0].environment !== sample.environment) throw Error('窗口大小或浏览器已变化，请重置本组')
  rows.push(sample)
  const complete = rows.length === sampleCount
  const result = complete ? summarize(rows) : sample
  const previous = JSON.parse(localStorage.getItem(key) || 'null')
  const comparable = complete && previous?.environment === sample.environment
  const flagged = comparable ? regressions(previous.metrics, result) : []
  const lines = metrics.map(name => {
    const base = comparable ? '，基线 ' + previous.metrics[name].toFixed(1) : ''
    return labels[name] + ' ' + result[name].toFixed(1) + ' ms' + base + (flagged.includes(name) ? ' ↑ ≥10%' : '')
  })
  if (complete) sessionStorage.removeItem(group)
  else sessionStorage.setItem(group, JSON.stringify(rows))
  panel.textContent = [complete ? '五轮中位数' : '本轮 ' + rows.length + '/5', ...lines].join('\n') + '\n'
  if (complete && previous && !comparable) panel.append('环境不一致，未与已有基线比较。\n')
  if (complete) {
    button(panel, previous ? '替换本机基线' : '保存本机基线', event => {
      localStorage.setItem(key, JSON.stringify({ environment: sample.environment, metrics: result }))
      event.currentTarget.disabled = true
      event.currentTarget.textContent = '已保存'
    })
  }
  button(panel, complete ? '重新测量' : '下一轮', restart)
}

function clickTime(control) {
  return new Promise(resolve => {
    control.addEventListener('click', event => resolve(event.timeStamp), { capture: true, once: true })
  })
}

// User think time is excluded. Each response ends after the control state changes and a paint opportunity.
export async function measureSession(panel, openDiagram) {
  const sample = { environment: environment() }
  let hidden = document.hidden
  const checkVisibility = () => { if (document.hidden) hidden = true }
  document.addEventListener('visibilitychange', checkVisibility)

  async function ready(test, from = 0) {
    const deadline = performance.now() + 30000
    while (performance.now() < deadline) {
      await frame()
      if (!test()) continue
      await frame()
      if (hidden || environment() !== sample.environment) throw Error('页面进入后台或尺寸改变，本轮无效')
      if (test()) return performance.now() - from
    }
    throw Error('等待界面就绪超时，本轮无效')
  }

  const processButton = () => document.querySelectorAll('.devdock-page button[aria-pressed]')[1]
  try {
    const [shell, devdock] = await Promise.all([
      ready(() => document.querySelector('.layout-root button.command-trigger:not([disabled])')),
      ready(() => processButton() && !processButton().disabled),
    ])
    sample.shellMs = shell
    sample.devdockMs = devdock

    panel.textContent = '请点击 DevDock 顶栏「显示进程」'
    const show = await clickTime(processButton())
    sample.processMs = await ready(() => document.querySelector('.devdock-shell.inspector-open'), show)

    panel.textContent = 'DevDock 响应已记录\n'
    const from = await clickTime(button(panel, '打开示例流程图'))
    panel.textContent = '正在等待流程图…'
    openDiagram()
    sample.diagramMs = await ready(() => diagramReady(document), from)

    panel.textContent = '请点击图表内的「查看源码」'
    const toggle = await clickTime(document.querySelector('.md-mermaid-view-toggle'))
    sample.toggleMs = await ready(() => document.querySelector('.md-mermaid-code:not([hidden])'), toggle)
    return sample
  } finally {
    document.removeEventListener('visibilitychange', checkVisibility)
  }
}

// Imported before the unchanged entry script on the isolated, loopback-only measurement page.
export async function start() {
  if (location.hostname !== '127.0.0.1' || location.pathname !== '/measure.html' || window.__TAURI_INTERNALS__) {
    throw Error('The timing fixture requires the local browser preview')
  }
  window.__TAURI_INTERNALS__ = previewBridge()
  const panel = document.createElement('aside')
  panel.style.cssText = 'position:fixed;bottom:16px;left:16px;z-index:99999;background:#152929;color:#fff;white-space:pre-wrap;padding:14px;border-radius:10px;font:14px/1.6 system-ui'
  panel.setAttribute('role', 'status')
  document.body.append(panel)
  panel.textContent = '正在测量主界面和 DevDock…'
  try {
    const sample = await measureSession(panel, () => { location.hash = '/markdown?file=' + file })
    record(panel, sample)
  } catch (error) {
    panel.textContent = error.message + '\n'
    button(panel, '重试', restart)
    button(panel, '重置本组', () => {
      sessionStorage.removeItem(key + ':' + document.querySelector('script[type="module"][src]').src)
      restart()
    })
  }
}
