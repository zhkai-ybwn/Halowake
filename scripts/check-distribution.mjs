import { createHash } from 'node:crypto'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const digest = data => createHash('sha256').update(data).digest('hex')
const ids = data => String(data).toLowerCase().match(/\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b/g) ?? []

export function reviewMaterials(restricted, artifacts) {
  const originals = new Set(Object.values(restricted).map(digest))
  const markers = new Set(Object.entries(restricted).filter(([name]) => name.endsWith('.csv')).flatMap(([, data]) => ids(data)))
  const names = Object.keys(restricted).map(name => basename(name).toLowerCase())
  for (const [name, data] of Object.entries(artifacts)) {
    const content = String(data).toLowerCase()
    if (originals.has(digest(data)) || ids(content).some(id => markers.has(id))
      || names.some(n => basename(name).toLowerCase() === n || content.includes(n))) {
      throw Error('Excluded test material found in distribution')
    }
  }
}

function files(path) {
  if (statSync(path).isFile()) return [path]
  return readdirSync(path).flatMap(name => files(join(path, name)))
}

function contents(paths) {
  return Object.fromEntries(paths.flatMap(files).map(path => [path, readFileSync(path)]))
}

// Run in the checked-out release source, before publishing. Do not log any historical values.
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const omitted = [...readFileSync('.gitattributes', 'utf8').matchAll(/^\/(\S+) export-ignore\r?$/gm)].map(m => m[1])
  if (!omitted.some(path => path.endsWith('comparison.csv'))) throw Error('Missing source export rules')
  const restricted = contents(omitted)
  const dist = process.argv[2] || 'dist'
  const artifacts = contents(['README.md', 'README.en.md', 'README.zh-CN.md', 'docs/privacy.md', 'docs/releases', dist])
  reviewMaterials(restricted, artifacts)

  const manifest = JSON.parse(readFileSync(join(dist, 'third-party-manifest.json'), 'utf8'))
  const notice = manifest.noticesText
  if (typeof notice !== 'string' || !notice.startsWith('Halowake third-party notices\n')
    || manifest.noticesSha256 !== digest(notice)
    || manifest.version !== JSON.parse(readFileSync('package.json', 'utf8')).version
    || !['480 Design', 'CC BY 4.0', 'Pictogrammers', 'Apache License', 'Mozilla Public License'].every(x => notice.includes(x))
    || manifest.components.some(c => !c.notices.length || c.notices.some(n => !notice.includes('[' + n.id + ']')))) {
    throw Error('Incomplete distribution notices')
  }
  console.log('Distribution material checked. Components:', manifest.components.length, 'Notice SHA-256:', manifest.noticesSha256)
}
