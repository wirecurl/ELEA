// Writes Lucide icons as vector drawables: node apps/android/scripts/lucide.mjs heart map-pin …
// They come from the web app's lucide-react, so both apps show the same drawings.
import { writeFile } from 'node:fs/promises'

const icons = new URL('../../web/node_modules/lucide-react/dist/esm/icons/', import.meta.url)
const drawables = new URL('../app/src/main/res/drawable/', import.meta.url)

/** Lucide draws with a few SVG shapes; vector drawables know only paths. */
function path([shape, a]) {
  const n = (name) => Number(a[name] ?? 0)
  switch (shape) {
    case 'path':
      return a.d
    case 'line':
      return `M${n('x1')} ${n('y1')}L${n('x2')} ${n('y2')}`
    case 'polyline':
      return `M${a.points}`
    case 'polygon':
      return `M${a.points}Z`
    case 'circle':
    case 'ellipse': {
      const rx = Number(a.rx ?? a.r)
      const ry = Number(a.ry ?? a.r)
      return `M${n('cx') - rx} ${n('cy')}a${rx} ${ry} 0 1 0 ${2 * rx} 0a${rx} ${ry} 0 1 0 ${-2 * rx} 0Z`
    }
    case 'rect': {
      const r = Number(a.rx ?? a.ry ?? 0)
      const [w, h] = [n('width') - 2 * r, n('height') - 2 * r]
      const arc = (x, y) => (r === 0 ? '' : `a${r} ${r} 0 0 1 ${x} ${y}`)
      return `M${n('x') + r} ${n('y')}h${w}${arc(r, r)}v${h}${arc(-r, r)}h${-w}${arc(-r, -r)}v${-h}${arc(r, -r)}Z`
    }
    default:
      throw new Error(`cannot draw <${shape}>`)
  }
}

/** Icons that point along the reading direction turn around with it. */
const mirrored = /(^|-)(left|right)(-|$)|^log-/

for (const name of process.argv.slice(2)) {
  const { __iconData: icon } = await import(new URL(`${name}.mjs`, icons))
  if (!icon) throw new Error(`${name} is another name of an icon; its file says which`)
  const paths = icon.node.map(
    (node) => `    <path
        android:fillColor="${node[1].fill === 'currentColor' ? '#000000' : '#00000000'}"
        android:pathData="${path(node)}"
        android:strokeColor="#000000"
        android:strokeLineCap="round"
        android:strokeLineJoin="round"
        android:strokeWidth="2" />
`,
  )
  const drawable = `<?xml version="1.0" encoding="utf-8"?>
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"${mirrored.test(name) ? '\n    android:autoMirrored="true"' : ''}
    android:viewportWidth="24"
    android:viewportHeight="24">
${paths.join('')}</vector>
`
  await writeFile(new URL(`lucide_${name.replaceAll('-', '_')}.xml`, drawables), drawable)
}
