// DOM and network of the board page. Project text only goes in as text nodes.

import {
  NEXT_LIMIT,
  blockerTexts,
  changed,
  lastCheck,
  pickLanguage,
  reasonText,
  relativeTime,
  sections,
  signature,
  since,
  statusText,
  text,
} from './view.js';

const POLL_MS = 5000;
const REFRESH_MS = 1000;
const TIMEOUT_MS = 15000;
const KEY_ITEM = 'agent-ctl-board-key';
const SECTIONS = ['needsYou', 'inProgress', 'next', 'backlog', 'done'];
const EMPTY = {
  needsYou: 'emptyNeedsYou',
  inProgress: 'emptyInProgress',
  next: 'emptyNext',
  backlog: 'emptyBacklog',
  done: 'emptyDone',
};

const lang = pickLanguage(navigator.languages);
const t = (key, ...values) => text(lang, key, ...values);
const byId = (id) => document.getElementById(id);
const search = byId('search');
const dialog = byId('details');

const view = { query: '', showAllNext: false, showBacklog: false, showDone: false };
let key = '';
let snapshot = null;
let shown = '';
let refreshError = null;
let refreshing = false;
/** Age of the data when it arrived, and the local moment of arrival. */
let age = 0;
let receivedAt = 0;
let connection = 'ok';
let timer = 0;
let inFlight = false;
/** The card in the dialog, and what of it is already loaded. */
let openId = null;
let openMeta = '';
let openText = '';

function element(tag, className, content) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (content !== undefined) node.textContent = content;
  return node;
}

function takeKey() {
  const found = /^#key=([0-9a-f]+)$/.exec(location.hash);
  if (found) {
    key = found[1];
    try {
      sessionStorage.setItem(KEY_ITEM, key);
    } catch {
      // Without storage the key lasts until the page is reloaded.
    }
    history.replaceState(null, '', location.pathname + location.search);
  } else if (!key) {
    try {
      key = sessionStorage.getItem(KEY_ITEM) ?? '';
    } catch {
      key = '';
    }
  }
}

async function request(path) {
  const response = await fetch(path, {
    headers: { 'X-Board-Key': key },
    cache: 'no-store',
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  const body = await response.json().catch(() => null);
  return { status: response.status, body };
}

function schedule(delay) {
  clearTimeout(timer);
  if (connection !== 'badKey' && document.visibilityState === 'visible') {
    timer = setTimeout(poll, delay);
  }
}

async function poll() {
  if (inFlight || connection === 'badKey') return;
  inFlight = true;
  clearTimeout(timer);
  const usedKey = key;
  try {
    const { status, body } = await request('/api/snapshot');
    if (status === 401) {
      // A newer link may have arrived while this request was running.
      if (usedKey === key) connection = 'badKey';
    } else if (status === 200 && body) {
      connection = 'ok';
      receive(body);
    } else {
      connection = 'lost';
    }
  } catch {
    connection = 'lost';
  }
  inFlight = false;
  renderStatus();
  schedule(refreshing && connection === 'ok' ? REFRESH_MS : POLL_MS);
}

function receive(body) {
  age = body.ageSeconds;
  receivedAt = performance.now();
  refreshing = body.refreshing;
  refreshError = body.refreshError;
  if (changed(shown, body.snapshot, refreshError)) {
    snapshot = body.snapshot;
    shown = signature(snapshot, refreshError);
    render();
  }
}

const dataAge = () => age + (performance.now() - receivedAt) / 1000;

/** The header age and the connection banner, which change with time. */
function renderStatus() {
  let message = '';
  if (connection === 'badKey') message = t('badKey');
  else if (connection === 'lost') message = t('lost');
  byId('connection').hidden = !message;
  // Only this part is announced, and only when it changes; the age ticks beside it.
  const announced = byId('connection-text');
  if (announced.textContent !== message) announced.textContent = message;
  byId('connection-age').textContent = connection === 'lost' && snapshot
    ? t('dataFrom', relativeTime(lang, dataAge()))
    : '';
  byId('updated').textContent = snapshot ? t('updated', relativeTime(lang, dataAge())) : '';
  byId('loading').hidden = snapshot !== null || connection !== 'ok';
  for (const node of document.querySelectorAll('[data-since]')) {
    node.textContent = t('claimUpdated', since(lang, node.dataset.since, Date.now()));
  }
}

function cardButton(card, titles) {
  const button = element('button', 'card');
  button.type = 'button';
  button.dataset.card = card.id;
  const line = (className, content) => button.append(element('span', className, content));
  line('card-title', card.title);
  line('card-meta', `${card.id} · ${card.priority}`);
  if (card.column === 'needs_you' && card.attention) {
    const reason = reasonText(lang, card.attention);
    line('card-mark', reason.label);
    if (reason.message) line('card-line', reason.message);
  }
  if (card.column === 'in_progress') {
    if (card.claim) line('card-line', t('agent', card.claim.agent ?? t('unknown')));
    line('card-line', t('worktree', card.claim?.worktree ?? card.worktree));
    if (lastCheck(card)) line('card-line', t('lastCheck', lastCheck(card)));
    if (card.claim) {
      line('card-line', t('claimUpdated', since(lang, card.claim.updatedAt, Date.now())));
      button.lastChild.dataset.since = card.claim.updatedAt;
    }
    if (card.unclaimed) line('card-mark', t('noClaim'));
  }
  if (card.column === 'backlog' && card.blockers.length) {
    line('card-line', t('blockedBy', blockerTexts(lang, card, titles).join('; ')));
  }
  button.addEventListener('click', () => openCard(card.id));
  const item = element('li');
  item.append(button);
  return item;
}

const titlesById = () => new Map(snapshot.cards.map((card) => [card.id, card.title]));

const cardNode = (id) => [...document.querySelectorAll('[data-card]')]
  .find((node) => node.dataset.card === id);

function render() {
  if (!snapshot) return;
  const focused = document.activeElement?.dataset?.card;
  document.title = `${snapshot.project} — ${t('board')}`;
  byId('project').textContent = snapshot.project;
  byId('worktree').textContent = `${t('worktree', snapshot.selectedWorktree)} ·`;
  byId('board').hidden = false;
  renderDiagnostics();

  const titles = titlesById();
  const shownSections = sections(snapshot.cards, view);
  for (const name of SECTIONS) {
    const { total, cards } = shownSections[name];
    byId(`title-${name}`).textContent = `${t(name)} (${total})`;
    byId(`list-${name}`).replaceChildren(...cards.map((card) => cardButton(card, titles)));
    const empty = byId(`empty-${name}`);
    empty.hidden = total > 0;
    empty.textContent = t(shownSections.searching ? 'noMatches' : EMPTY[name]);
  }

  const toggleNext = byId('toggle-next');
  toggleNext.hidden = shownSections.searching || shownSections.next.total <= NEXT_LIMIT;
  toggleNext.textContent = view.showAllNext
    ? t('showFirst', NEXT_LIMIT)
    : t('showAll', shownSections.next.total);
  toggleNext.setAttribute('aria-expanded', String(view.showAllNext));
  for (const [name, flag] of [['backlog', 'showBacklog'], ['done', 'showDone']]) {
    const toggle = byId(`toggle-${name}`);
    toggle.hidden = shownSections.searching || shownSections[name].total === 0;
    toggle.textContent = view[flag] ? t('hide') : t('show', shownSections[name].total);
    toggle.setAttribute('aria-expanded', String(view[flag]));
  }

  if (focused !== undefined && !dialog.open) cardNode(focused)?.focus({ preventScroll: true });
  if (dialog.open) renderDialog();
}

function renderDiagnostics() {
  const alarm = !snapshot.complete || Boolean(refreshError);
  const warning = byId('warning');
  const messages = [];
  if (!snapshot.complete) messages.push(t('incomplete'));
  if (refreshError) messages.push(t('refreshFailed', refreshError));
  warning.hidden = !alarm;
  warning.textContent = messages.join(' ');

  const details = byId('diagnostics');
  const list = snapshot.diagnostics;
  details.hidden = list.length === 0;
  details.classList.toggle('alarm', alarm);
  byId('diagnostics-summary').textContent = t(alarm ? 'problems' : 'notes', list.length);
  byId('diagnostics-list').replaceChildren(...list.map((entry) => {
    const where = [entry.task, entry.worktree].filter(Boolean).join(', ');
    return element('li', '', where ? `${where}: ${entry.message}` : entry.message);
  }));
}

function detailsList(card) {
  const list = element('dl');
  const add = (label, value) => {
    if (value === '' || value === null || value === undefined) return;
    const definition = element('dd');
    if (Array.isArray(value)) {
      const items = element('ul');
      items.append(...value.map((entry) => element('li', '', entry)));
      definition.append(value.length ? items : t('none'));
    } else {
      definition.textContent = value;
    }
    list.append(element('dt', '', t(label)), definition);
  };
  const when = (iso) => {
    const date = new Date(iso);
    return Number.isNaN(date.getTime()) ? iso : date.toLocaleString(lang);
  };

  add('status', statusText(lang, card.status));
  add('priority', card.priority);
  add('summary', card.summary);
  if (card.attention) {
    const reason = reasonText(lang, card.attention);
    add('waits', reason.message ? `${reason.label}: ${reason.message}` : reason.label);
  }
  add('worktreeLabel', card.worktree);
  const titles = titlesById();
  const blocked = new Map(card.blockers.map((blocker) => [blocker.id, blocker.reason]));
  add('dependsOn', card.dependsOn.map((id) => {
    const name = titles.has(id) ? `${titles.get(id)} (${id})` : id;
    return blocked.has(id) ? `${name} — ${t(blocked.get(id))}` : name;
  }));
  const claim = card.claim;
  if (!claim) {
    add('claim', t('none'));
    return list;
  }
  add('claimAgent', claim.agent ?? t('unknown'));
  add('claimWorktree', claim.worktree ?? t('unknown'));
  add('claimStatus', statusText(lang, claim.liveStatus));
  add('claimedAt', when(claim.claimedAt));
  add('updatedAt', when(claim.updatedAt));
  add('expiresAt', claim.expired ? `${when(claim.expiresAt)} (${t('expired')})` : when(claim.expiresAt));
  add('note', claim.note);
  add('checks', claim.checks);
  return list;
}

/** Brings the open dialog up to date without touching what did not change. */
function renderDialog() {
  const card = snapshot.cards.find((entry) => entry.id === openId);
  byId('details-gone').hidden = card !== undefined;
  if (!card) return;
  byId('details-title').textContent = card.title;
  const meta = JSON.stringify([card, [...titlesById()]]);
  if (meta !== openMeta) {
    openMeta = meta;
    const id = element('p', 'muted', `${card.id} · ${card.priority}`);
    byId('details-meta').replaceChildren(id, detailsList(card));
  }
  const version = `${card.worktree}\n${card.path}\n${card.revision}`;
  if (version !== openText) {
    openText = version;
    loadText(card);
  }
}

async function loadText(card) {
  const version = openText;
  const status = byId('details-status');
  const body = byId('details-text');
  byId('details-path').textContent = card.path;
  status.textContent = body.hidden ? t('loading') : '';
  let failure = '';
  let loaded = null;
  try {
    const response = await request(`/api/cards/${encodeURIComponent(card.id)}`);
    if (response.status === 200 && response.body) loaded = response.body.text;
    else if (response.status === 401) failure = t('badKey');
    else failure = response.body?.error ?? String(response.status);
  } catch (error) {
    failure = error.message;
  }
  // The dialog may show another card or version by now.
  if (version !== openText || openId !== card.id) return;
  if (loaded === null) {
    status.textContent = t('cardFailed', failure);
    body.hidden = true;
    // Try again with the next change.
    openText = '';
  } else {
    status.textContent = '';
    body.textContent = loaded;
    body.hidden = false;
  }
}

function openCard(id) {
  openId = id;
  openMeta = '';
  openText = '';
  byId('details-text').textContent = '';
  byId('details-text').hidden = true;
  byId('details-status').textContent = '';
  dialog.showModal();
  dialog.scrollTop = 0;
  renderDialog();
}

function setUp() {
  document.documentElement.lang = lang;
  document.title = t('board');
  byId('search-label').textContent = t('search');
  byId('loading').textContent = t('loading');
  byId('details-close').textContent = t('close');
  byId('details-gone').textContent = t('gone');
  byId('details-file').textContent = t('cardFile');

  search.addEventListener('input', () => {
    view.query = search.value;
    render();
  });
  for (const [button, flag] of [['toggle-next', 'showAllNext'], ['toggle-backlog', 'showBacklog'], ['toggle-done', 'showDone']]) {
    byId(button).addEventListener('click', () => {
      view[flag] = !view[flag];
      render();
    });
  }
  byId('details-close').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => {
    // The card button may have been drawn again since the dialog opened.
    (cardNode(openId) ?? search).focus();
    openId = null;
  });
  document.addEventListener('keydown', (event) => {
    if (dialog.open || event.ctrlKey || event.metaKey || event.altKey) return;
    const typing = event.target.closest?.('input, textarea, select, [contenteditable]');
    if (event.key === '/' && !typing) {
      event.preventDefault();
      search.focus();
    } else if (event.key === 'Escape' && search.value) {
      event.preventDefault();
      search.value = '';
      view.query = '';
      render();
    }
  });
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') poll();
    else clearTimeout(timer);
  });
  window.addEventListener('hashchange', () => {
    const previous = key;
    takeKey();
    if (key !== previous) {
      connection = 'ok';
      poll();
    }
  });
  setInterval(() => {
    if (document.visibilityState === 'visible') renderStatus();
  }, 1000);
}

setUp();
takeKey();
if (!key) connection = 'badKey';
renderStatus();
if (document.visibilityState === 'visible') poll();
