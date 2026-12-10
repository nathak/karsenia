// The dependency graph of the open chat's project: who imports whom. The server builds it (`fs_graph`) and writes the Mermaid text; this file
// lays the files out and draws them as SVG. A file name only ever goes into textContent and into SVG text (never innerHTML).

// ---- pure helpers (tested) ----

/** The folder a path sits in, to `depth` parts (`a/b/c.ts` → `a` at 1, `a/b` at 2); the empty text for a file at the top. */
export function folderOf(path, depth = 1) {
  const parts = String(path).split('/')
  parts.pop()
  return parts.slice(0, depth).join('/')
}

/** A calm colour for a folder: the same folder always gets the same one. */
export function folderColor(folder) {
  let h = 0
  for (const c of String(folder)) h = (h * 31 + c.charCodeAt(0)) >>> 0
  return `hsl(${h % 360} 45% 55%)`
}

/** The ids a node leads to and is led to by. */
export function neighbors(edges, id) {
  const inn = []
  const out = []
  for (const [a, b] of edges) {
    if (a === id && b !== id) out.push(b)
    if (b === id && a !== id) inn.push(a)
  }
  return { in: inn, out }
}

/** The `n` nodes most files depend on (ties by path). */
export function topIn(nodes, n) {
  return [...nodes].filter(x => x.inn > 0).sort((a, b) => b.inn - a.inn || (a.path < b.path ? -1 : 1)).slice(0, n)
}

/** The box that holds every position, for fitting the view. */
export function fitBox(pos, w = 150, h = 30) {
  if (!pos.size) return { x: 0, y: 0, w: 1, h: 1 }
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity
  for (const p of pos.values()) { x0 = Math.min(x0, p.x); y0 = Math.min(y0, p.y); x1 = Math.max(x1, p.x + w); y1 = Math.max(y1, p.y + h) }
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/**
 * Rows from the top: a file sits below every file that depends on it, so what many files use ends up at the bottom. Loops are cut at the
 * edge that closes them (found by walking the graph without recursion), the rows come from the longest path, and the order inside a row is
 * the folder, then the average place of its neighbours in the row above (two sweeps). Deterministic.
 * `nodes`: [{ id, path }]; `edges`: [[from, to, kind]]. Returns a Map id → { x, y, layer, order }.
 */
export function layered(nodes, edges, gapX = 180, gapY = 70, maxCols = 10) {
  const ids = nodes.map(n => n.id)
  const known = new Set(ids)
  const out = new Map(ids.map(id => [id, []]))
  for (const [a, b] of edges) if (a !== b && known.has(a) && known.has(b)) out.get(a).push(b)
  // The edges that close a loop are left out of the rows.
  const state = new Map()
  const back = new Set()
  for (const root of ids) {
    if (state.has(root)) continue
    const stack = [[root, 0]]
    state.set(root, 1)
    while (stack.length) {
      const top = stack[stack.length - 1]
      const list = out.get(top[0])
      if (top[1] < list.length) {
        const next = list[top[1]++]
        if (!state.has(next)) { state.set(next, 1); stack.push([next, 0]) } else if (state.get(next) === 1) back.add(top[0] + '>' + next)
      } else { state.set(top[0], 2); stack.pop() }
    }
  }
  const dag = new Map(ids.map(id => [id, []]))
  const indeg = new Map(ids.map(id => [id, 0]))
  for (const [a, list] of out) for (const b of list) if (!back.has(a + '>' + b)) { dag.get(a).push(b); indeg.set(b, indeg.get(b) + 1) }
  const layer = new Map(ids.map(id => [id, 0]))
  const queue = ids.filter(id => indeg.get(id) === 0)
  for (let i = 0; i < queue.length; i++) {
    const a = queue[i]
    for (const b of dag.get(a)) {
      layer.set(b, Math.max(layer.get(b), layer.get(a) + 1))
      indeg.set(b, indeg.get(b) - 1)
      if (indeg.get(b) === 0) queue.push(b)
    }
  }
  const path = new Map(nodes.map(n => [n.id, n.path]))
  const rows = []
  for (const id of ids) { const l = layer.get(id); (rows[l] = rows[l] || []).push(id) }
  for (let l = 0; l < rows.length; l++) rows[l] = (rows[l] || []).sort((a, b) => (folderOf(path.get(a), 2) < folderOf(path.get(b), 2) ? -1 : folderOf(path.get(a), 2) > folderOf(path.get(b), 2) ? 1 : path.get(a) < path.get(b) ? -1 : 1))
  const order = new Map()
  const place = () => rows.forEach(row => row.forEach((id, i) => order.set(id, i)))
  place()
  const incoming = new Map(ids.map(id => [id, []]))
  for (const [a, list] of dag) for (const b of list) incoming.get(b).push(a)
  for (let sweep = 0; sweep < 2; sweep++) {
    for (let l = 1; l < rows.length; l++) {
      const mean = id => { const up = incoming.get(id); return up.length ? up.reduce((s, u) => s + order.get(u), 0) / up.length : order.get(id) }
      const keyed = rows[l].map(id => [mean(id), order.get(id), id])
      keyed.sort((p, q) => p[0] - q[0] || p[1] - q[1])
      rows[l] = keyed.map(k => k[2])
      rows[l].forEach((id, i) => order.set(id, i))
    }
  }
  // A row longer than `maxCols` is folded into several lines, so a project of hundreds of files stays about as wide as it is tall.
  const pos = new Map()
  let line = 0
  for (const [l, row] of rows.entries()) {
    row.forEach((id, i) => pos.set(id, { x: (i % maxCols) * gapX, y: (line + Math.floor(i / maxCols)) * gapY, layer: l, order: i }))
    line += Math.max(1, Math.ceil(row.length / maxCols))
  }
  return pos
}

// ---- the view ----

const SVG = 'http://www.w3.org/2000/svg'
const NODE_W = 150
const NODE_H = 30
const MAX_NODES = 600
const MAX_EDGES = 3000
const ALL_EDGES = 1500

function svg(tag, attrs = {}, text) {
  const node = document.createElementNS(SVG, tag)
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v))
  if (text !== undefined) node.textContent = text
  return node
}

const baseName = path => path.replace(/\/$/, '').split('/').pop() || path
const GENERIC = new Set(['mod.rs', 'lib.rs', 'main.rs', 'index.ts', 'index.js', 'index.tsx', 'index.jsx', '__init__.py', 'index.mjs'])
/** The name on a node: the file name, with its folder when the name alone says nothing (`mod.rs`, `index.ts`). */
export function shortName(path) {
  const parts = path.replace(/\/$/, '').split('/')
  const name = parts.pop() || path
  return GENERIC.has(name) && parts.length ? `${parts.pop()}/${name}` : name
}

export function initGraph({ $, el, t, ask, openFile, toast, cur }) {
  const st = { data: null, scope: '', all: [], sel: null, hot: new Set(), pos: new Map(), view: { x: 0, y: 0, k: 1 }, allEdges: false, busy: false }
  const box = $('gr-svg')
  const main = $('main')

  function show(on) {
    main.classList.toggle('graphing', on)
    if (on) main.classList.remove('editing', 'terminal')
  }

  function load(scope) {
    if (st.busy) return
    st.busy = true
    st.scope = scope
    $('gr-note').textContent = t('grLoading')
    ask({ op: 'fs_graph', path: scope }, m => {
      st.busy = false
      if (m.kind === 'fs_error') { $('gr-note').textContent = m.data.message; return }
      st.data = m.data
      st.sel = null
      st.hot = new Set()
      if (!scope) st.all = folders(m.data.graph.nodes)
      render()
    })
  }

  /** The folders of the project to pick a scope from (two levels). */
  function folders(nodes) {
    const set = new Set()
    for (const n of nodes) for (const d of [1, 2]) { const f = folderOf(n.path, d); if (f) set.add(f) }
    return [...set].sort()
  }

  function fillScope() {
    const select = $('gr-scope')
    select.replaceChildren(Object.assign(el('option', '', t('grAll')), { value: '' }), ...st.all.map(f => Object.assign(el('option', '', f), { value: f })))
    select.value = st.scope
  }

  function render() {
    const { graph, mermaid } = st.data
    fillScope()
    const shown = graph.nodes.filter(n => n.inn + n.out > 0)
    const orphans = graph.nodes.length - shown.length
    const g = graph.stats
    const bits = [t('grStats').replace('{n}', shown.length).replace('{e}', graph.edges.length).replace('{c}', graph.cycles.length)]
    if (orphans) bits.push(t('grOrphans').replace('{n}', orphans))
    if (g.unresolved) bits.push(t('grUnresolved').replace('{n}', g.unresolved))
    if (g.unreadable) bits.push(t('grUnreadable').replace('{n}', g.unreadable))
    if (graph.truncated.files || graph.truncated.edges || graph.truncated.time) bits.push(t('grTruncated'))
    $('gr-note').textContent = bits.join(' · ')
    $('gr-mermaid').disabled = !mermaid
    st.pos = new Map()
    const tooBig = shown.length > MAX_NODES || graph.edges.length > MAX_EDGES
    box.replaceChildren()
    if (!shown.length) { $('gr-empty').textContent = t('grEmpty'); $('gr-empty').hidden = false } else if (tooBig) { $('gr-empty').textContent = t('grTooBig').replace('{n}', shown.length); $('gr-empty').hidden = false } else {
      $('gr-empty').hidden = true
      st.pos = layered(shown, graph.edges)
      draw()
      fit()
    }
    side()
  }

  function nodeById(id) { return st.data.graph.nodes[id] }

  function draw() {
    const { graph } = st.data
    const root = svg('g', { id: 'gr-g' })
    const edges = svg('g', { class: 'gr-edges' })
    const nodes = svg('g', { class: 'gr-nodes' })
    const sel = st.sel
    const drawAll = st.allEdges || graph.edges.length <= ALL_EDGES
    for (const [a, b, kind] of graph.edges) {
      const p = st.pos.get(a), q = st.pos.get(b)
      if (!p || !q) continue
      const touches = sel !== null && (a === sel || b === sel)
      const hot = st.hot.has(a) && st.hot.has(b)
      if (!drawAll && !touches) continue
      const x1 = p.x + NODE_W / 2, y1 = p.y + NODE_H, x2 = q.x + NODE_W / 2, y2 = q.y
      const mid = Math.max(20, Math.abs(y2 - y1) / 2)
      const cls = 'gr-edge' + (touches ? ' on' : sel !== null || st.hot.size ? ' dim' : '') + (hot ? ' cycle' : '') + (kind === 'mod' ? ' mod' : '')
      edges.append(svg('path', { d: `M${x1} ${y1} C${x1} ${y1 + mid} ${x2} ${y2 - mid} ${x2} ${y2}`, class: cls }))
    }
    const near = sel === null ? null : new Set([sel, ...st.data.graph.edges.flatMap(([a, b]) => (a === sel ? [b] : b === sel ? [a] : []))])
    for (const [id, p] of st.pos) {
      const n = nodeById(id)
      const dim = (near && !near.has(id)) || (st.hot.size && !st.hot.has(id))
      const cls = 'gr-node' + (id === sel ? ' sel' : '') + (n.cycle !== null && n.cycle !== undefined ? ' cyc' : '') + (n.outside ? ' out' : '') + (dim ? ' dim' : '')
      const g = svg('g', { class: cls, transform: `translate(${p.x} ${p.y})`, tabindex: 0, role: 'button' })
      g.append(svg('title', {}, n.path), svg('rect', { width: NODE_W, height: NODE_H, rx: 6, style: `stroke:${folderColor(folderOf(n.path, 1))}` }), svg('text', { x: 8, y: 19 }, shortName(n.path).slice(0, 22)))
      g.addEventListener('click', event => { event.stopPropagation(); choose(id) })
      g.addEventListener('dblclick', event => { event.stopPropagation(); openNode(id) })
      g.addEventListener('keydown', event => { if (event.key === 'Enter') choose(id) })
      nodes.append(g)
    }
    root.append(edges, nodes)
    box.replaceChildren(root)
    applyView()
  }

  function choose(id) {
    st.sel = st.sel === id ? null : id
    st.hot = new Set()
    draw()
    side()
  }

  function openNode(id) {
    const n = nodeById(id)
    if (n.kind === 'package') return
    show(false)
    openFile(n.path)
  }

  function applyView() {
    const g = box.querySelector('#gr-g')
    if (g) g.setAttribute('transform', `translate(${st.view.x} ${st.view.y}) scale(${st.view.k})`)
  }

  function fit() {
    const b = fitBox(st.pos, NODE_W, NODE_H)
    const w = box.clientWidth || 800, h = box.clientHeight || 500
    const k = Math.min(1, Math.max(0.05, Math.min((w - 40) / b.w, (h - 40) / b.h)))
    st.view = { k, x: 20 - b.x * k + Math.max(0, (w - 40 - b.w * k) / 2), y: 20 - b.y * k }
    applyView()
  }

  function listItem(text, onClick, title) {
    const b = el('button', 'gr-item', text)
    b.type = 'button'
    if (title) b.title = title
    b.addEventListener('click', onClick)
    return b
  }

  function side() {
    const panel = $('gr-side')
    panel.replaceChildren()
    if (!st.data) return
    const { graph } = st.data
    if (st.sel !== null) {
      const n = nodeById(st.sel)
      const nb = neighbors(graph.edges, st.sel)
      panel.append(el('h4', '', n.path))
      if (n.kind !== 'package') {
        const open = el('button', 'primary', t('grOpenFile'))
        open.type = 'button'
        open.addEventListener('click', () => openNode(st.sel))
        panel.append(open)
      }
      for (const [label, list] of [[t('grIn'), nb.in], [t('grOut'), nb.out]]) {
        panel.append(el('div', 'gr-h', `${label} (${list.length})`))
        for (const id of list.slice(0, 60)) panel.append(listItem(nodeById(id).path, () => choose(id)))
      }
    }
    panel.append(el('div', 'gr-h', t('grTop')))
    for (const n of topIn(graph.nodes, 15)) panel.append(listItem(`${n.inn} · ${n.path}`, () => { if (st.pos.has(n.id)) choose(n.id) }))
    panel.append(el('div', 'gr-h', t('grCycles')))
    if (!graph.cycles.length) panel.append(el('div', 'muted', t('grNoCycles')))
    graph.cycles.slice(0, 50).forEach((members, k) => {
      panel.append(listItem(t('grCycleItem').replace('{n}', members.length) + ' · ' + members.slice(0, 3).map(id => baseName(nodeById(id).path)).join(', '), () => { st.sel = null; st.hot = new Set(members); draw(); side() }, members.map(id => nodeById(id).path).join('\n')))
      void k
    })
    if (graph.stats.external.length) {
      panel.append(el('div', 'gr-h', t('grExternal')))
      panel.append(el('div', 'muted', graph.stats.external.slice(0, 15).map(([name, n]) => `${name} ${n}`).join(' · ')))
    }
  }

  // pan and zoom
  // A press that moves a few pixels pans the view (and captures the pointer then); one that does not is a click on a node or on the background.
  let drag = null
  let moved = false
  box.addEventListener('pointerdown', event => { drag = { x: event.clientX, y: event.clientY, vx: st.view.x, vy: st.view.y, id: event.pointerId }; moved = false })
  box.addEventListener('pointermove', event => {
    if (!drag) return
    const dx = event.clientX - drag.x, dy = event.clientY - drag.y
    if (!moved && Math.hypot(dx, dy) < 4) return
    if (!moved) { moved = true; box.setPointerCapture(drag.id) }
    st.view.x = drag.vx + dx
    st.view.y = drag.vy + dy
    applyView()
  })
  box.addEventListener('pointerup', () => { drag = null })
  box.addEventListener('click', () => {
    if (moved) { moved = false; return }
    if (st.sel !== null || st.hot.size) { st.sel = null; st.hot = new Set(); draw(); side() }
  })
  box.addEventListener('wheel', event => {
    event.preventDefault()
    const rect = box.getBoundingClientRect()
    const mx = event.clientX - rect.left, my = event.clientY - rect.top
    const k = Math.min(3, Math.max(0.05, st.view.k * (event.deltaY < 0 ? 1.12 : 1 / 1.12)))
    st.view.x = mx - (mx - st.view.x) * (k / st.view.k)
    st.view.y = my - (my - st.view.y) * (k / st.view.k)
    st.view.k = k
    applyView()
  }, { passive: false })

  let timer = 0
  $('gr-scope').addEventListener('change', () => { clearTimeout(timer); timer = setTimeout(() => load($('gr-scope').value), 250) })
  $('gr-refresh').addEventListener('click', () => load(st.scope))
  $('gr-fit').addEventListener('click', fit)
  $('gr-close').addEventListener('click', () => show(false))
  $('gr-all-edges').addEventListener('change', () => { st.allEdges = $('gr-all-edges').checked; if (st.data) draw() })
  $('gr-mermaid').addEventListener('click', async () => {
    if (!st.data) return
    const text = '```mermaid\n' + st.data.mermaid + '```\n'
    try { await navigator.clipboard.writeText(text); toast(t('grCopied')) } catch { toast(t('grCopyFailed')) }
  })
  $('fs-graph').addEventListener('click', () => {
    show(true)
    load(cur() || '')
  })

  return {
    /** A chat was opened: the graph belonged to the one before. */
    reset() { show(false); st.data = null; st.sel = null; st.hot = new Set(); st.all = []; st.scope = ''; st.busy = false; box.replaceChildren(); $('gr-side').replaceChildren(); $('gr-note').textContent = '' },
    close() { show(false) },
  }
}
