// Pure functions of the board page: no DOM and no network.
// The server decides the column of every card; nothing here repeats those rules.

export const NEXT_LIMIT = 5;

export const COLUMNS = {
  needs_you: 'needsYou',
  in_progress: 'inProgress',
  next: 'next',
  backlog: 'backlog',
  done: 'done',
};

const STRINGS = {
  en: {
    needsYou: 'Needs you',
    inProgress: 'In progress',
    next: 'Next',
    backlog: 'Backlog',
    done: 'Done',
    emptyNeedsYou: 'Nothing waits for you.',
    emptyInProgress: 'Nothing is in progress.',
    emptyNext: 'No task is ready to start.',
    emptyBacklog: 'The backlog is empty.',
    emptyDone: 'No finished tasks yet.',
    noMatches: 'Nothing matches the search.',
    board: 'board',
    search: 'Search',
    loading: 'Loading…',
    worktree: 'Worktree: {0}',
    updated: 'Updated {0}.',
    justNow: 'just now',
    ago: '{0} ago',
    showAll: 'Show all ({0})',
    showFirst: 'Show the first {0}',
    show: 'Show ({0})',
    hide: 'Hide',
    accept: 'Accept the result',
    question: 'Answer the question',
    blocked: 'Remove the block',
    claim_expired: 'The claim expired',
    claim_unreadable: 'The claim cannot be read',
    noReason: 'No reason is recorded.',
    noClaim: 'No claim',
    agent: 'Agent: {0}',
    lastCheck: 'Last check: {0}',
    claimUpdated: 'Claim updated {0}',
    blockedBy: 'Blocked by: {0}',
    open: 'not finished',
    missing: 'no card',
    incomplete: 'Some data could not be read, so the board may be incomplete.',
    refreshFailed: 'The board could not be refreshed. It shows older data. {0}',
    problems: 'Problems ({0})',
    notes: 'Notes ({0})',
    lost: 'No connection to the board server. Is `agent-ctl board serve` still running?',
    dataFrom: 'The data is from {0}.',
    badKey: 'The board was restarted or the link is old. Open the new link from the terminal.',
    close: 'Close',
    gone: 'This card is no longer on the board.',
    status: 'Status',
    priority: 'Priority',
    summary: 'Summary',
    waits: 'Waits for you',
    worktreeLabel: 'Worktree',
    dependsOn: 'Depends on',
    claim: 'Claim',
    claimStatus: 'Claim status',
    claimAgent: 'Agent',
    claimWorktree: 'Claim worktree',
    claimedAt: 'Claimed',
    updatedAt: 'Claim updated',
    expiresAt: 'Expires',
    expired: 'expired',
    note: 'Note',
    checks: 'Checks',
    none: 'none',
    unknown: 'unknown',
    cardFile: 'Card file',
    cardFailed: 'Cannot load the card file. {0}',
    proposed: 'proposed',
    ready: 'ready',
    in_progress: 'in progress',
    status_blocked: 'blocked',
    local_accepted: 'waits for acceptance',
    status_done: 'done',
    deferred: 'deferred',
  },
  uk: {
    needsYou: 'Потрібні ви',
    inProgress: 'У роботі',
    next: 'Далі',
    backlog: 'Беклог',
    done: 'Завершені',
    emptyNeedsYou: 'На вас нічого не чекає.',
    emptyInProgress: 'Зараз нічого не виконується.',
    emptyNext: 'Немає задач, готових до старту.',
    emptyBacklog: 'Беклог порожній.',
    emptyDone: 'Завершених задач ще немає.',
    noMatches: 'За пошуком нічого не знайдено.',
    board: 'дошка',
    search: 'Пошук',
    loading: 'Завантаження…',
    worktree: 'Worktree: {0}',
    updated: 'Оновлено {0}.',
    justNow: 'щойно',
    ago: '{0} тому',
    showAll: 'Показати всі ({0})',
    showFirst: 'Показати перші {0}',
    show: 'Показати ({0})',
    hide: 'Сховати',
    accept: 'Прийміть результат',
    question: 'Дайте відповідь на питання',
    blocked: 'Зніміть перешкоду',
    claim_expired: 'Бронювання прострочене',
    claim_unreadable: 'Бронювання не вдається прочитати',
    noReason: 'Причину не записано.',
    noClaim: 'Без бронювання',
    agent: 'Агент: {0}',
    lastCheck: 'Остання перевірка: {0}',
    claimUpdated: 'Бронювання оновлено {0}',
    blockedBy: 'Чекає на: {0}',
    open: 'не завершена',
    missing: 'немає картки',
    incomplete: 'Частину даних не вдалося прочитати, тому дошка може бути неповною.',
    refreshFailed: 'Дошку не вдалося оновити, показано старі дані. {0}',
    problems: 'Проблеми ({0})',
    notes: 'Зауваження ({0})',
    lost: "Немає зв'язку із сервером дошки. Чи досі працює `agent-ctl board serve`?",
    dataFrom: 'Дані отримано {0}.',
    badKey: 'Дошку перезапущено або посилання застаріло. Відкрийте нове посилання з термінала.',
    close: 'Закрити',
    gone: 'Цієї картки вже немає на дошці.',
    status: 'Стан',
    priority: 'Пріоритет',
    summary: 'Опис',
    waits: 'Чекає на вас',
    worktreeLabel: 'Worktree',
    dependsOn: 'Залежить від',
    claim: 'Бронювання',
    claimStatus: 'Стан бронювання',
    claimAgent: 'Агент',
    claimWorktree: 'Worktree бронювання',
    claimedAt: 'Заброньовано',
    updatedAt: 'Бронювання оновлено',
    expiresAt: 'Діє до',
    expired: 'прострочене',
    note: 'Нотатка',
    checks: 'Перевірки',
    none: 'немає',
    unknown: 'невідомо',
    cardFile: 'Файл картки',
    cardFailed: 'Не вдалося завантажити файл картки. {0}',
    proposed: 'запропонована',
    ready: 'готова',
    in_progress: 'у роботі',
    status_blocked: 'заблокована',
    local_accepted: 'чекає прийняття',
    status_done: 'завершена',
    deferred: 'відкладена',
  },
};

const UNITS = {
  en: {
    second: { one: 'second', other: 'seconds' },
    minute: { one: 'minute', other: 'minutes' },
    hour: { one: 'hour', other: 'hours' },
    day: { one: 'day', other: 'days' },
  },
  uk: {
    second: { one: 'секунду', few: 'секунди', many: 'секунд', other: 'секунди' },
    minute: { one: 'хвилину', few: 'хвилини', many: 'хвилин', other: 'хвилини' },
    hour: { one: 'годину', few: 'години', many: 'годин', other: 'години' },
    day: { one: 'день', few: 'дні', many: 'днів', other: 'дня' },
  },
};

export function pickLanguage(languages) {
  return String(languages?.[0] ?? '').toLowerCase().startsWith('uk') ? 'uk' : 'en';
}

export function text(lang, key, ...values) {
  const template = STRINGS[lang][key] ?? key;
  return template.replace(/\{(\d+)\}/g, (_, index) => String(values[Number(index)] ?? ''));
}

export function plural(lang, count, unit) {
  const forms = UNITS[lang][unit];
  const form = forms[new Intl.PluralRules(lang).select(count)] ?? forms.other;
  return `${count} ${form}`;
}

export function relativeTime(lang, seconds) {
  const value = Math.max(0, Math.floor(seconds));
  if (value < 5) return text(lang, 'justNow');
  const [size, unit] = value < 60 ? [1, 'second']
    : value < 3600 ? [60, 'minute']
    : value < 86400 ? [3600, 'hour']
    : [86400, 'day'];
  return text(lang, 'ago', plural(lang, Math.floor(value / size), unit));
}

/** Relative time of an ISO timestamp, or "unknown". */
export function since(lang, iso, now) {
  const then = Date.parse(iso);
  return Number.isNaN(then) ? text(lang, 'unknown') : relativeTime(lang, (now - then) / 1000);
}

export function statusText(lang, status) {
  const key = status === 'blocked' || status === 'done' ? `status_${status}` : status;
  return Object.hasOwn(STRINGS[lang], key) ? STRINGS[lang][key] : status;
}

export function reasonText(lang, attention) {
  const { reason, message } = attention;
  return {
    label: text(lang, reason),
    message: message || (reason === 'blocked' ? text(lang, 'noReason') : ''),
  };
}

export function groupCards(cards) {
  const groups = { needsYou: [], inProgress: [], next: [], backlog: [], done: [] };
  for (const card of cards) groups[COLUMNS[card.column] ?? 'backlog'].push(card);
  return groups;
}

export function matches(card, query) {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return true;
  return [card.id, card.title, card.summary, card.worktree, card.claim?.agent, card.claim?.worktree, card.claim?.note]
    .some((value) => String(value ?? '').toLocaleLowerCase().includes(needle));
}

/**
 * What each section shows: `total` cards pass the search, `cards` are visible.
 * With a search, every match is visible.
 */
export function sections(cards, { query = '', showAllNext = false, showBacklog = false, showDone = false } = {}) {
  const searching = query.trim() !== '';
  const groups = groupCards(cards.filter((card) => matches(card, query)));
  const section = (list, limit) => ({ total: list.length, cards: list.slice(0, limit) });
  return {
    searching,
    needsYou: section(groups.needsYou, Infinity),
    inProgress: section(groups.inProgress, Infinity),
    next: section(groups.next, searching || showAllNext ? Infinity : NEXT_LIMIT),
    backlog: section(groups.backlog, searching || showBacklog ? Infinity : 0),
    done: section(groups.done, searching || showDone ? Infinity : 0),
  };
}

export function lastCheck(card) {
  return card.claim?.checks?.at(-1) ?? '';
}

export function blockerTexts(lang, card, titles) {
  return card.blockers.map(({ id, reason }) => {
    const title = titles.get(id);
    return `${title ? `${title} (${id})` : id} — ${text(lang, reason)}`;
  });
}

/** Everything a response can change on screen, apart from the age of the data. */
export function signature(snapshot, refreshError) {
  const { generatedAt, ...visible } = snapshot;
  return JSON.stringify([visible, refreshError ?? null]);
}

export function changed(previous, snapshot, refreshError) {
  return previous !== signature(snapshot, refreshError);
}
