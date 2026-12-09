// Generic brief generator extracted from dexrs's orchestration workflow.
// Usage: node gen.mjs <brief-name> [extra-file]
// Reads reports/*.json + prompts.mjs, appends the required JSON output schema,
// and writes briefs/<brief-name>.md.

import fs from 'node:fs'
import path from 'node:path'

const dir = path.dirname(new URL(import.meta.url).pathname)
const rep = name => {
  const p = path.join(dir, 'reports', `${name}.json`)
  return fs.existsSync(p) ? JSON.parse(fs.readFileSync(p, 'utf8')) : null
}

// Upstream reports are injected so dependent briefs receive exact API summaries.
globalThis.__REPORTS = {
  formatCore: rep('format-core'),
  insn: rep('insn'),
  fixtures: rep('fixtures'),
  formatMeta: rep('format-meta'),
  container: rep('container'),
  diff: rep('diff'),
  cli: rep('cli'),
}

const R = globalThis.__REPORTS
const M = await import(path.join(dir, 'prompts.mjs'))
const name = process.argv[2]
const extra = process.argv[3] ? fs.readFileSync(process.argv[3], 'utf8') : ''

let text
switch (name) {
  case 'format-core':
    text = M.FORMAT_CORE
    break
  case 'insn':
    text = M.INSN
    break
  case 'format-meta':
    text = M.FORMAT_META(R.formatCore)
    break
  case 'container':
    text = M.CONTAINER(R.formatCore)
    break
  case 'diff':
    text = M.DIFF(R.formatCore, R.formatMeta, R.insn, R.fixtures)
    break
  case 'cli':
    text = M.CLI(R.formatCore, R.formatMeta, R.insn, R.container)
    break
  default: {
    let m
    if ((m = name.match(/^review-(\w+)-(spec|robust)$/))) {
      const u = M.UNITS.find(x => x.unit === m[1])
      text = M.reviewer(u.unit, u.paths, m[2], u.impl)
    } else if ((m = name.match(/^fix-(\w+)$/))) {
      const u = M.UNITS.find(x => x.unit === m[1])
      const findings = JSON.parse(extra)
      text = M.fixer(u.unit, u.fixPaths, findings, u.fixNote || '')
    } else if ((m = name.match(/^gate-(\d+)$/))) {
      let prev = extra ? JSON.parse(extra) : null
      if (!prev && Number(m[1]) > 1) {
        prev = { gate: rep(`gate-${Number(m[1]) - 1}`), repair: rep('repair') }
      }
      text = M.GATE(Number(m[1]), prev)
    } else if (name === 'repair') {
      text = M.REPAIR(path.join(dir, 'reports', 'gate-1.json'))
    } else {
      throw new Error(`unknown brief: ${name}`)
    }
  }
}

const extraFile = path.join(dir, 'briefs', `${name}.extra.md`)
if (fs.existsSync(extraFile)) {
  text += '\n\n' + fs.readFileSync(extraFile, 'utf8')
}

const schema = name.startsWith('review-')
  ? M.FINDINGS_SCHEMA
  : name.startsWith('fix-') || name === 'repair'
    ? M.FIX_SCHEMA
    : name.startsWith('gate-')
      ? M.GATE_SCHEMA
      : M.IMPL_SCHEMA

const reportPath = path.join(dir, 'reports', `${name}.json`)
text +=
  `\n\n## Reporting\n\n` +
  `When you are finished, write your report as one JSON object to ${reportPath} ` +
  `(overwrite it if it exists) matching this JSON Schema exactly, then make your ` +
  `final message that same JSON object and nothing else:\n\n` +
  `\`\`\`json\n${JSON.stringify(schema, null, 2)}\n\`\`\`\n`

fs.mkdirSync(path.join(dir, 'briefs'), { recursive: true })
fs.writeFileSync(path.join(dir, 'briefs', `${name}.md`), text)
console.log(path.join(dir, 'briefs', `${name}.md`), text.length)
