// README presentation for the two pinned diagram-canvas 1.8 layouts.
// Keep the canvas paths, labels, direction, motion preference and evidence tooltips.
import { execFileSync } from 'node:child_process'
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const [, , canvas, views] = process.argv
const read = file => readFileSync(file, 'utf8')
const dir = import.meta.dirname
const symbols = read(join(dir, 'symbols.svg')).match(/<defs>[\s\S]*<\/defs>/)[0]
const threats = [
  ['TM-01', 'API key exposure', 'Omit the cloud key on loopback.', '#5ff1ca'],
  ['TM-02', 'Code and query exposure', 'Review inputs before sharing.', '#ffa477'],
]
const notes = threats.flatMap(([id]) => {
  const lines = read(join(views, id + '.notes.md')).split('\n')
  for (const entry of ['T1', 'C1']) {
    if (!lines.some(line => line.startsWith(`- ${id}-${entry} `))) throw Error(`Missing ${id}-${entry}`)
  }
  return lines.filter(line => line.startsWith(`- ${id}-`))
    .map(line => line.replace('- ', `- @source->${id} `))
})

for (const mobile of [false, true]) {
  const name = mobile ? 'threat-model-mobile' : 'threat-model'
  copyFileSync(join(dir, name + '.txt'), join(views, name + '.txt'))
  writeFileSync(join(views, name + '.notes.md'), notes.join('\n') + '\n')
  const output = join(views, name + '.svg')
  execFileSync(process.execPath, [canvas, 'export', views, '--diagram', name, '--out', output])
  const graph = read(output)
  // These offsets align the artwork to the three nodes in the exported layout.
  const layout = mobile ? '-32 -32 528 248' : '16 -56 784 144'
  if (!graph.includes(`viewBox="${layout}"`)) throw Error(`Check the new ${name} layout before publishing.`)
  const [x0, y0] = layout.split(' ')
  const [width, height] = mobile ? [464, 742] : [816, 428]
  const [left, center, right] = mobile ? [104, 232, 360] : [152, 408, 664]
  const split = mobile ? 232 : 569
  const y = mobile ? 354 : 134
  const foot = mobile ? 496 : 278

  const flows = threats.map(([id, , , color], i) => `
    [data-edge$="${id}"],[data-edge$="${id}"]+.dotted-flow {
      stroke:${color};transform-origin:${i ? 536 : 280}px 28px;
      transform:scaleX(${mobile ? 1 : 2.5});vector-effect:non-scaling-stroke
    }
    [data-edge$="${id}"] {marker-end:url(#tip-${id})}
    [data-label$="${id}"]+text {fill:${color}}
  `).join('')

  const records = threats.map(([id, title, action, color], i) => `
    <marker id="tip-${id}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="${mobile ? 5 : 4}" markerHeight="${mobile ? 5 : 9}" preserveAspectRatio="none" orient="auto" markerUnits="strokeWidth">
      <path d="M0 0L10 5 0 10 2 5Z" fill="${color}"/>
    </marker>
    <g transform="translate(${mobile ? 30 : 32 + 392 * i} ${foot + (mobile ? 98 * i : 0)})">
      <path d="M0 0H${mobile ? 404 : 358}" stroke="${color}" stroke-opacity=".44"/>
      <path d="M0 0H49" stroke="${color}" stroke-width="3"/>
      <text y="36" class="id" fill="${color}">${id}-T1</text>
      <text x="96" y="36" class="risk">${title}</text>
      <text y="65" class="id" fill="${color}">${id}-C1</text>
      <text x="96" y="65" class="action">${action}</text>
    </g>`).join('')

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img" aria-labelledby="heading">
<title id="heading">Information disclosure in local and hosted embeddings</title>
<desc>Code or a query goes to the local model over loopback or to OpenRouter over HTTPS. TM-01-T1 covers API key exposure. TM-02-T1 covers disclosure to the external provider.</desc>
${symbols}
<style>
  text {font-family:system-ui,sans-serif}
  .graph>rect,.graph [data-node],.graph [data-node]+svg,.graph .subtitle,.graph [data-label],.graph g>path[stroke="#334155"] {display:none}
  .graph [data-node]~g {clip-path:none;transform:translate(62px,${mobile ? 131 : 86}px)}
  .graph [data-node="TM-02"]~g {transform:translate(62px,${mobile ? 139 : 94}px)}
  .graph [data-node="source"]~g {transform:translate(62px,${mobile ? -22 : 86}px)}
  .graph .node-label {font-size:${mobile ? 24 : 21}px;font-weight:680;letter-spacing:-.4px;text-anchor:middle}
  .graph .edge-label {font-size:${mobile ? 17 : 15}px;font-weight:600;transform:translateY(${mobile ? -6 : 21}px)}
  .graph .flow {stroke-width:2.4;stroke-opacity:.8}
  .graph [data-label$="TM-02"]+text {transform:translate(${mobile ? 5 : -9}px,${mobile ? -6 : 21}px)}
  @media(prefers-reduced-motion:reduce){.graph .flow{stroke-opacity:1}}
  .graph .dotted-flow {stroke-width:4.5;stroke-dasharray:1 17}
  .id {font:600 ${mobile ? 17 : 16}px ui-monospace,monospace}
  .risk {fill:#f4f8ff;font-size:${mobile ? 21 : 18}px;font-weight:650;letter-spacing:-.35px}
  .action {fill:#c0d0e0;font-size:${mobile ? 17 : 15}px}
  .context {font-size:${mobile ? 17 : 15}px;fill:#b0c1d9;text-anchor:middle}
  ${flows}
</style>
<rect width="100%" height="100%" fill="#061324"/>
<svg width="${width}" height="${foot - 12}" overflow="hidden">
  <rect width="100%" height="100%" fill="url(#dots)"/>
  <rect x="${split}" y="${mobile ? 270 : 0}" width="${width - split}" height="100%" fill="#ff6652" opacity=".055"/>
  <path d="M${split} ${mobile ? 270 : 0}V${foot - 12}" stroke="#ff9665" stroke-dasharray="6 6" stroke-width="1.5"/>
  <rect x="${split + 4}" y="${mobile ? 270 : 0}" width="7" height="100%" fill="url(#hatch)"/>
  ${mobile ? '<path d="M232 270H464" stroke="#ff9665" stroke-dasharray="6 6"/>' : ''}
  <use href="#server" x="${left}" y="${y}"/>
  <use href="#process" x="${center}" y="${mobile ? 80 : y}"/>
  <use href="#planet" x="${right}" y="${y}"/>
</svg>
<g class="context">
  ${mobile ? '' : '<text x="152" y="37">Developer workstation</text><text x="681" y="37" fill="#ffb38f">External provider</text><text x="490" y="37" fill="#ffb38f">Trust boundary</text><path d="M555 26L563 32 555 38Z" fill="#ffa477"/>'}
  ${mobile ? '' : '<text x="280" y="162">No API key</text><text x="527" y="162">API key</text>'}
  <text x="${left}" y="${y + 115}">127.0.0.1</text>
  <text x="${center}" y="${mobile ? 189 : 249}">Code or query</text>
  <text x="${right}" y="${y + 115}">${mobile ? 'External provider' : 'Hosted model'}</text>
</g>
<g transform="translate(0 ${mobile ? 152 : 106})">
${graph.replace('<svg ', `<svg class="graph" overflow="visible" x="${x0}" y="${y0}" `)}
</g>
${records}
<g transform="translate(0 ${height - 26})" font-size="${mobile ? 16 : 15}" fill="#b4c6df">
  <path d="M30-26H${width - 30}" stroke="#243449"/>
  <text x="30" y="5"><tspan fill="#91baff" font-weight="650">STRIDE</tspan><tspan dx="14">Information disclosure</tspan></text>
  <path d="M${width - 148} 4v-5m6 5v-9m6 9v-14" stroke="#ff946d" stroke-width="3.7"/>
  <text x="${width - 30}" y="5" text-anchor="end" fill="#ffb393">High impact</text>
</g>
</svg>\n`
  writeFileSync(join(dir, '..', name + '.svg'), svg.replace(/^ +$/gm, ''))
}
