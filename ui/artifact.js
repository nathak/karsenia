// Artifacts: a fenced html/svg/mermaid/markdown block (or a file) shown in a frame next to the chat. The page only sends the text to the host and
// frames the address it gets back: the host serves it from its own port with a header that sandboxes it, so nothing here reads or runs it.
// The frame's `sandbox` is exactly `allow-scripts` (or nothing when scripts are off): never `allow-same-origin`, which would hand it the page.
import { artifactKind, artifactFileKind } from './util.js'

export function initArtifact({ $, el, t, send, toast }) {
  const dlg = $('art-dlg')
  let asked = 0
  let cur = null

  function frame() {
    const old = dlg.querySelector('iframe')
    if (old) old.remove()
    const f = document.createElement('iframe')
    // Scripts may be turned off for an HTML page; Markdown never has any (a diagram needs its own library's script).
    f.setAttribute('sandbox', cur.kind === 'markdown' || (cur.kind === 'html' && !cur.scripts) ? '' : 'allow-scripts')
    f.setAttribute('referrerpolicy', 'no-referrer')
    f.setAttribute('title', cur.title || t('artTitle'))
    f.src = cur.kind === 'html' && !cur.scripts ? `${cur.url}?js=0` : cur.url
    dlg.append(f)
  }

  function show(d) {
    cur = { url: d.url, kind: d.kind, title: d.title, scripts: true }
    dlg.replaceChildren()
    const head = el('div', 'art-head')
    const title = el('span', 'art-title', d.title || t('artTitle'))
    const kind = el('span', 'art-kind', d.kind)
    head.append(title, kind)
    if (d.kind === 'html') {
      const label = el('label', 'art-js')
      const box = document.createElement('input')
      box.type = 'checkbox'
      box.checked = true
      box.onchange = () => { cur.scripts = box.checked; frame() }
      label.append(box, document.createTextNode(' ' + t('artScripts')))
      head.append(label)
    }
    const tab = el('a', 'art-tab', t('artOpenTab'))
    tab.href = d.url
    tab.target = '_blank'
    tab.rel = 'noopener noreferrer'
    const close = el('button', 'art-close', t('artClose'))
    close.type = 'button'
    close.onclick = () => dlg.close()
    head.append(tab, close)
    dlg.append(head)
    frame()
    if (!dlg.open) dlg.show()
  }
  dlg.addEventListener('close', () => dlg.replaceChildren())

  return {
    /** The Preview button of a code block, or null when the block is not one an artifact can be made of. */
    button(lang, text) {
      const kind = artifactKind(lang)
      if (!kind) return null
      const b = el('button', 'cb-copy', t('artPreview'))
      b.type = 'button'
      b.onclick = () => { asked += 1; send({ op: 'artifact_preview', kind, text, req: asked }) }
      return b
    },
    /** The Preview button of a tool row that wrote a file, or null when the file is not one an artifact can be made of. */
    fileButton(path, sid) {
      if (!artifactFileKind(path)) return null
      const b = el('button', 'cb-copy', t('artPreview'))
      b.type = 'button'
      b.title = t('artFileTip')
      // The button sits in the row's <summary>: a click must not fold or unfold the card.
      b.onclick = e => { e.preventDefault(); e.stopPropagation(); asked += 1; send({ op: 'artifact_file', sid, path, req: asked }) }
      return b
    },
    /** The host's answer: the address to frame. */
    reply(d) {
      if (d && d.url && d.req === asked) show(d)
      else if (!d?.url) toast(t('artFailed'))
    },
  }
}
