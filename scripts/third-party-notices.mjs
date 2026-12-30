// Vite passes the IDs of modules retained by Rollup. No network services or package code are used.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { dirname, isAbsolute, join, relative } from 'node:path'

const read = file => readFileSync(file, 'utf8')
const json = file => JSON.parse(read(file))
const hash = input => createHash('sha256').update(input).digest('hex')
const supplements = json('scripts/notice-supplements.json')
const npm = json('package-lock.json').packages
const cargo = read('src-tauri/Cargo.lock')
const components = new Map()
const texts = new Map()
const icons = []
const platforms = {
  win32: ['x86_64-pc-windows-msvc'],
  darwin: ['x86_64-apple-darwin', 'aarch64-apple-darwin'],
  linux: ['x86_64-unknown-linux-gnu'],
}
const triple = process.env.TAURI_ENV_TARGET_TRIPLE
const targets = triple && triple !== 'universal-apple-darwin' ? [triple] : platforms[process.platform]
if (!targets?.every(t => platforms[process.platform]?.includes(t))) throw Error('Unsupported notice target')

function include(item, source, body) {
  const text = body.trim().replace(/\r\n/g, '\n')
  if (!text || text.includes('\0')) throw Error(`Invalid notice for ${item.name} (${source})`)
  const id = hash(text).slice(0, 20)
  texts.set(id, text)
  item.notices.push({ source, id })
}

function supplement(item, key) {
  const { url, blob, text } = supplements[key]
  const digest = createHash('sha1').update(`blob ${Buffer.byteLength(text)}\0${text}`).digest('hex')
  if (digest !== blob) throw Error(`Changed upstream license for ${key}`)
  include(item, url + ' (Git blob ' + blob + ')', text)
}

function collect(item, dir, extra) {
  if (!item.license || !item.integrity || !item.source.startsWith('https://')) throw Error(`Incomplete metadata for ${item.name}`)
  item.notices = []
  const files = readdirSync(dir, { withFileTypes: true })
    .filter(file => file.isFile() && /^_?(licen[cs]es?|copyright|copying|notice|unlicense)($|[. _-])/i.test(file.name))
    .map(file => file.name)
  if (extra && !files.includes(extra)) files.push(extra)
  for (const file of files.sort()) include(item, file, read(join(dir, file)))

  const { name, license } = item
  const options = license.replace(/^\((.*)\)$/, '$1').split(/\s*(?:\/| OR )\s*/)
  item.selected = license
    .replace('(Apache-2.0 OR MIT) AND', 'MIT AND')
    .replace('(MIT OR Apache-2.0) AND', 'MIT AND')
  if (!license.includes(' AND ') && options.includes('Apache-2.0')) {
    item.selected = 'Apache-2.0'
    include(item, 'Apache License 2.0', read('node_modules/dompurify/LICENSE'))
  } else if (!license.includes(' AND ') && options.includes('MIT')) item.selected = 'MIT'

  if (/^(?:objc2|block2|dispatch2)/.test(name)) supplement(item, 'objc2Info')
  if (!item.notices.length || item.notices.every(n => n.source.includes('/objc2/'))) {
    if (name === 'fastdom') include(item, 'README.md', read(join(dir, 'README.md')).split('## License').at(-1))
    else if (name === 'css-render' || name.startsWith('@css-render/')) supplement(item, 'css-render')
    else if (name === 'convert_case') supplement(item, 'convert_case')
    else if (/^webview2-com/.test(name)) supplement(item, 'webview2')
    else if (/^(objc|block2|dispatch$)/.test(name)) supplement(item, 'objc2')
    else if (name === 'alloc-stdlib') include(item, 'alloc-no-stdlib/LICENSE', sibling('alloc-no-stdlib'))
    else if (/^phf($|_)/.test(name)) include(item, 'phf/LICENSE', sibling('phf'))
    else if (license === 'MPL-2.0') include(item, 'MPL 2.0', read('node_modules/dompurify/LICENSE-MPL'))
    else if (name === 'vdirs') {
      const { author } = json(join(dir, 'package.json'))
      if (author !== '07akioni') throw Error('Unexpected vdirs author')
      include(item, 'MIT text with package author attribution', supplements['css-render'].text
        .replace('Copyright (c) 2020 07akioni', 'Package author: ' + author))
      item.review = 'Author from package metadata. Confirm copyright attribution with upstream.'
    } else throw Error(`Missing license for ${name} ${item.version}`)
  }
  components.set(`${item.ecosystem}:${name}@${item.version}`, item)
}

const ids = json(0)
const paths = new Set()
for (const id of ids) {
  const file = relative('.', id.replace(/^\0/, '').split('?')[0]).replaceAll('\\', '/')
  const key = file.match(/^(node_modules\/(?:.*\/node_modules\/)?(?:@[^/]+\/)?[^/]+)\//)?.[1]
  if (key) paths.add(key)
}
for (const prefix of ['solar', 'mdi']) {
  const dir = 'node_modules/@iconify-json/' + prefix
  const info = json(dir + '/info.json')
  const source = json(dir + '/icons.json')
  const selected = json(`src/assets/icons/${prefix}-collection.json`)
  if (selected.prefix !== prefix || !Object.keys(selected.icons).length) throw Error('Missing ' + prefix)
  for (const kind of ['icons', 'aliases']) {
    for (const [name, icon] of Object.entries(selected[kind])) {
      if (JSON.stringify(icon) !== JSON.stringify(source[kind]?.[name])) throw Error('Icon differs from attributed set')
    }
  }
  icons.push({ name: info.name, author: info.author, license: info.license, icons: Object.keys(selected.icons).sort(), aliases: Object.keys(selected.aliases).sort() })
  paths.add(dir)
}
for (const dir of [...paths].sort()) {
  const { name, version, license } = json(dir + '/package.json')
  const lock = npm[dir]
  if (!lock || lock.version !== version) throw Error('Unexpected package ' + dir)
  const item = { ecosystem: 'npm', name, version, license: license || lock.license ||
    (name === 'khroma' && read(join(dir, 'license')).includes('The MIT License') ? 'MIT' : null), source: lock.resolved, integrity: lock.integrity }
  if (name.startsWith('@iconify-json/')) {
    item.license = json(dir + '/info.json').license.spdx
    item.selected = item.license
    item.notices = []
    if (name.endsWith('/mdi')) {
      supplement(item, 'mdi')
      include(item, 'Apache License 2.0', read('node_modules/dompurify/LICENSE'))
    } else include(item, 'Attribution', 'Solar by 480 Design — CC BY 4.0. https://creativecommons.org/licenses/by/4.0/')
    components.set(`npm:${name}@${version}`, item)
  } else collect(item, dir)
}

// Cargo metadata also exposes optional/dev features. Restrict it to the platform's normal tree.
let packages
function sibling(name) {
  const file = [...packages.values()].filter(p => p.name === name).map(p => join(dirname(p.manifest_path), 'LICENSE')).find(f => existsSync(f))
  if (!file) throw Error('Missing shared license ' + name)
  return read(file)
}
const checksums = new Map(cargo.split('[[package]]').slice(1).map(block => [
  block.match(/^name = "(.+)"/m)?.[1] + '@' + block.match(/^version = "(.+)"/m)?.[1],
  block.match(/^checksum = "([0-9a-f]+)"/m)?.[1],
]))
const host = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (\S+)/m)?.[1]
if (!host) throw Error('Cannot determine Rust build host')
for (const target of targets) {
  const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--format-version=1',
    '--manifest-path', 'src-tauri/Cargo.toml', '--features', 'tauri/custom-protocol', '--filter-platform', target, '--filter-platform', host],
  { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }))
  packages = new Map(metadata.packages.map(p => [p.id, p]))
  const tree = execFileSync('cargo', ['tree', '--locked', '--manifest-path', 'src-tauri/Cargo.toml',
    '--features', 'tauri/custom-protocol', '--target', target, '--edges', 'normal', '--prefix', 'none', '--format', '{p}'],
  { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 })
  const normal = new Set([...tree.matchAll(/^([\w-]+) v(\S+)/gm)].map(([, name, version]) => name + '@' + version))
  for (const [id, pkg] of packages) {
    if (!normal.delete(pkg.name + '@' + pkg.version) || id === metadata.resolve.root) continue
    const { name, version } = pkg
    const key = name + '@' + version
    const prior = components.get('Cargo:' + key)
    if (prior) { prior.targets.push(target); continue }
    const checksum = checksums.get(key)
    if (!checksum || pkg.source !== 'registry+https://github.com/rust-lang/crates.io-index') throw Error('Unknown source for ' + key)
    const source = `https://static.crates.io/crates/${name}/${name}-${version}.crate`
    const dir = dirname(pkg.manifest_path)
    const licenseFile = pkg.license_file && (isAbsolute(pkg.license_file)
      ? relative(dir, pkg.license_file) : pkg.license_file)
    if (licenseFile && (isAbsolute(licenseFile) || licenseFile.includes('..'))) throw Error('Nonlocal license file ' + name)
    const license = pkg.license || (licenseFile && read(join(dir, licenseFile)).startsWith('MIT License') ? 'MIT' : licenseFile)
    collect({ ecosystem: 'Cargo', name, version, license,
      source, integrity: 'sha256-' + checksum, targets: [target] }, dir, licenseFile)
  }
  if (normal.size) throw Error('Missing normal dependencies from license inventory ' + [...normal].join(', '))
}

const entries = [...components].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0).map(([, item]) => item)
if (!entries.some(c => c.name === '@vue/runtime-core') || !entries.some(c => c.name === 'tauri')) throw Error('Incomplete distribution inventory')
const output = [
  'Halowake third-party notices', '',
  'Components retained in web chunks and the normal Cargo dependency graph for ' + targets.join(', ') + '.',
  'Build-only procedural macros may be listed. License options are retained below. Texts are indexed by digest.',
  'Source code, including MPL 2.0 covered files, is available from the exact source archives linked per component.',
  'No changes to upstream MPL source files. Recipients retain all rights under the applicable licenses.', '',
  'Icons — subsets selected from Iconify JSON, including alias targets. Original vector data retained.',
  ...icons.map(i => [i.name + ' by ' + i.author.name, i.author.url, i.license.spdx + ' ' + i.license.url,
    'Icons: ' + i.icons.join(', '), 'Aliases: ' + (i.aliases.join(', ') || 'none')].join('\n')),
  '', 'Components', ...entries.map(item => [
    '', item.ecosystem + ' ' + item.name + ' ' + item.version + ' — ' + item.license,
    'License used: ' + item.selected, 'Source: ' + item.source, ...(item.review ? [item.review] : []),
    ...item.notices.map(n => '[' + n.id + '] ' + n.source),
  ].join('\n')), '', 'Full texts', ...[...texts].map(([id, text]) => '\n[' + id + ']\n' + text), '',
].join('\n')
if (output.includes(process.cwd()) || output.includes(process.cwd().replaceAll('\\', '/'))) throw Error('Local path in notices')
process.stdout.write(JSON.stringify({ text: output, manifest: { version: npm[''].version, targets,
  noticesSha256: hash(output), icons, components: entries } }))
