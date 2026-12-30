import { readFileSync, writeFileSync, copyFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'
import { regressions } from './measure-interactions.mjs'

const baselineFile = new URL('./baselines/frontend-resources.json', import.meta.url)
const previewDir = resolve('node_modules/.tmp/halowake-performance')
const home = 'src/views/devdock/DevDockView.vue'
const reader = 'src/views/markdown-preview/MarkdownPreviewView.vue'

// Follow static dependencies only. Dynamic roots belong to the action that requests them.
export function resourceGroups(manifest) {
  const entries = Object.entries(manifest)
  function chunk(name) {
    const found = entries.filter(([, value]) => value?.name === name || value?.name?.startsWith(name + '-'))
    if (found.length !== 1) throw Error('Missing or ambiguous Vite chunk: ' + name)
    return found[0][0]
  }
  const core = chunk('mermaid.core')
  const flow = chunk('flowDiagram')
  const layout = chunk('dagre')
  const cynefin = chunk('cynefin')
  const visited = new Set()
  const loaded = new Set()
  const groups = {}
  function stage(label, roots) {
    const js = []
    const css = []
    function visit(key) {
      if (visited.has(key)) return
      visited.add(key)
      const item = manifest[key]
      if (!item?.file?.endsWith('.js')) throw Error('Missing JavaScript chunk: ' + key)
      for (const file of [item.file, ...(item.css ?? [])]) {
        if (loaded.has(file)) continue
        loaded.add(file)
        if (file.endsWith('.js')) js.push(file)
        else css.push(file)
      }
      for (const dependency of item.imports ?? []) visit(dependency)
    }
    roots.forEach(visit)
    groups[label + 'Js'] = js
    groups[label + 'Css'] = css
  }
  stage('entry', ['index.html'])
  if (visited.has(home)) throw Error('DevDock is no longer lazy-loaded')
  stage('devdock', [home])
  if ([reader, core, flow, layout, cynefin].some(key => visited.has(key))) {
    throw Error('Markdown or Mermaid loaded before opening a document')
  }
  stage('diagram', [reader, core, flow, layout])
  if (visited.has(cynefin)) throw Error('Unexpected Cynefin dependency in the flowchart')
  groups.mermaidCore = [manifest[core].file]
  groups.cynefin = [manifest[cynefin].file]
  return groups
}

function measure(directory) {
  const graph = JSON.parse(readFileSync(join(directory, '.vite/manifest.json'), 'utf8'))
  const metrics = {}
  for (const [name, files] of Object.entries(resourceGroups(graph))) {
    let bytes = 0
    let gzip = 0
    for (const file of files) {
      const data = readFileSync(join(directory, file))
      bytes += data.length
      gzip += gzipSync(data).length
    }
    metrics[name + 'Bytes'] = bytes
    metrics[name + 'Gzip'] = gzip
    console.log(name, bytes, 'bytes, gzip', gzip, 'bytes:', files.join(', '))
  }
  return metrics
}

// Generate a sibling page only in the dedicated local build. Never edit the shipped HTML.
function preparePreview() {
  const html = readFileSync(join(previewDir, 'index.html'), 'utf8')
  const probe = `<meta http-equiv="Content-Security-Policy" content="connect-src 'self'; img-src 'self' blob: data:">
    <script type="module">import { start } from "./measure-interactions.mjs"; start()</script>`
  if (!html.includes('<head>')) throw Error('Missing HTML head')
  copyFileSync(new URL('./measure-interactions.mjs', import.meta.url), join(previewDir, 'measure-interactions.mjs'))
  writeFileSync(join(previewDir, 'measure.html'), html.replace('<head>', '<head>' + probe))
}

async function main(args) {
  if (args.length === 1 && ['--build', '--preview'].includes(args[0])) {
    const { build, preview } = await import('vite')
    const options = { build: { outDir: previewDir, emptyOutDir: false, manifest: true } }
    await build(options)
    preparePreview()
    if (args[0] === '--preview') {
      await preview({ ...options, preview: { host: '127.0.0.1', port: 4186, strictPort: true, open: false } })
      console.log('Manual measurement: http://127.0.0.1:4186/measure.html')
      return
    }
    args = []
  }
  if (args.length > 2 || (args[1] && args[1] !== '--write-baseline') || args[0]?.startsWith('-')) {
    throw Error('Usage: node scripts/check-frontend-performance.mjs [dist] [--write-baseline]')
  }
  const metrics = measure(resolve(args[0] ?? previewDir))
  const environment = [process.platform, process.arch, process.version].join(' ')
  if (args[1] === '--write-baseline') {
    writeFileSync(baselineFile, JSON.stringify({ environment, metrics }, null, 2) + '\n')
    return
  }
  const expected = JSON.parse(readFileSync(baselineFile, 'utf8'))
  if (expected.environment !== environment) throw Error('Expected build environment: ' + expected.environment)
  const increases = regressions(expected.metrics, metrics)
  for (const key of increases) console.error(key, expected.metrics[key], '->', metrics[key])
  if (increases.length) throw Error('Growth >= 10%. Review the affected chunks before updating the baseline.')
  console.log('All resource metrics below the 10% growth threshold.')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main(process.argv.slice(2))
