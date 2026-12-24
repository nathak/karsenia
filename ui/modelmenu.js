// The model menu of a Claude chat: the models the program itself offers (the server builds the list), an effort sub-list and the
// older models under "more".
export function initModelMenu({ $, el, t, send }) {
  const button = $('model-btn')
  let data = null
  let sid = null
  let box = null
  const open = { more: false, effort: false }

  const name = label => label || t('modelDefault')
  const effortName = level => {
    if (!level) return t('modelDefaultMark')
    const key = 'effort_' + level
    return t(key) === key ? level : t(key)
  }

  function close() {
    if (!box) return
    box.remove()
    box = null
    document.removeEventListener('pointerdown', outside, true)
    document.removeEventListener('keydown', key, true)
  }
  const outside = e => { if (!box.contains(e.target) && !button.contains(e.target)) close() }
  const key = e => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close() } }

  function item(label, { checked, desc, more, act }) {
    const b = el('button', 'mm-item')
    b.type = 'button'
    b.append(el('span', 'mm-label', label), el('span', 'mm-mark', checked ? '✓' : more ? (more === 'open' ? '⌄' : '›') : ''))
    if (desc) b.title = desc
    b.addEventListener('click', act)
    return b
  }

  function draw() {
    const full = r => (r.value === 'default' && r.label ? `${t('modelDefault')} (${r.label})` : name(r.label))
    const row = r => item(full(r), { checked: r.checked, desc: r.desc, act: () => { close(); if (!r.checked) send({ op: 'set_model', sid, model: r.value }) } })
    const rows = data.rows.filter(r => !r.more).map(row)
    const older = data.rows.filter(r => r.more)
    if (data.efforts.length || older.length) rows.push(el('div', 'mm-sep'))
    if (data.efforts.length) {
      rows.push(item(`${t('effortShort')}: ${effortName(data.effort)}`, { more: open.effort ? 'open' : 'shut', act: () => { open.effort = !open.effort; draw() } }))
      if (open.effort) {
        for (const level of ['', ...data.efforts]) {
          const checked = (data.effort || '') === level
          const b = item(effortName(level), { checked, act: () => { close(); if (!checked) send({ op: 'set_effort', sid, effort: level }) } })
          b.classList.add('mm-sub')
          rows.push(b)
        }
      }
    }
    if (older.length) {
      rows.push(item(t('moreModels'), { more: open.more ? 'open' : 'shut', act: () => { open.more = !open.more; draw() } }))
      if (open.more) rows.push(...older.map(r => { const b = row(r); b.classList.add('mm-sub'); return b }))
    }
    box.replaceChildren(...rows)
  }

  button.addEventListener('click', () => {
    if (box) { close(); return }
    if (!data) return
    open.more = open.effort = false
    box = el('div', 'model-menu')
    const at = button.getBoundingClientRect()
    box.style.top = `${at.bottom + 4}px`
    box.style.left = `${Math.max(8, Math.min(at.left, window.innerWidth - 268))}px`
    document.body.append(box)
    draw()
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('keydown', key, true)
  })

  return {
    effortName,
    // The chat shown (null: none, or one with no model menu) and whether it can be changed now.
    show(chat, { busy, fallback }) {
      if (chat !== sid) { close(); data = null }
      sid = chat
      button.hidden = !chat
      button.disabled = busy
      if (busy) close()
      if (!chat) return
      button.textContent = `${data ? name(data.label) : name(fallback)} ⌄`
      button.title = t('modelNote')
    },
    busy(on) {
      button.disabled = on
      if (on) close()
    },
    ask(chat) { if (chat) send({ op: 'claude_menu', sid: chat }) },
    reply(from, d) {
      if (from !== sid) return
      data = d
      button.textContent = `${name(d.label)} ⌄`
      if (box) draw()
    },
  }
}
