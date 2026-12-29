import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import {
  NEXT_LIMIT,
  blockerTexts,
  changed,
  groupCards,
  lastCheck,
  matches,
  pickLanguage,
  plural,
  reasonText,
  relativeTime,
  sections,
  signature,
  since,
  statusText,
  text,
} from '../src/board/assets/view.js';

const card = (id, column, extra = {}) => ({
  id,
  column,
  title: `Title ${id}`,
  summary: '',
  worktree: 'main',
  blockers: [],
  claim: null,
  ...extra,
});

test('language follows the first browser language', () => {
  assert.equal(pickLanguage(['uk-UA', 'en']), 'uk');
  assert.equal(pickLanguage(['uk']), 'uk');
  assert.equal(pickLanguage(['en-US', 'uk']), 'en');
  assert.equal(pickLanguage([]), 'en');
  assert.equal(pickLanguage(undefined), 'en');
});

test('plurals follow the language rules', () => {
  const uk = [1, 2, 5, 11, 21, 22, 25].map((n) => plural('uk', n, 'minute'));
  assert.deepEqual(uk, [
    '1 хвилину', '2 хвилини', '5 хвилин', '11 хвилин', '21 хвилину', '22 хвилини', '25 хвилин',
  ]);
  assert.equal(plural('en', 1, 'hour'), '1 hour');
  assert.equal(plural('en', 2, 'day'), '2 days');
});

test('relative time picks a unit', () => {
  assert.equal(relativeTime('en', 0), 'just now');
  assert.equal(relativeTime('en', -30), 'just now');
  assert.equal(relativeTime('en', 59), '59 seconds ago');
  assert.equal(relativeTime('en', 61), '1 minute ago');
  assert.equal(relativeTime('uk', 7200), '2 години тому');
  assert.equal(relativeTime('uk', 5 * 86400), '5 днів тому');
  assert.equal(since('en', '2026-01-01T00:00:00Z', Date.parse('2026-01-01T00:02:00Z')), '2 minutes ago');
  assert.equal(since('en', 'nonsense', 0), 'unknown');
});

test('texts, statuses and reasons', () => {
  assert.equal(text('uk', 'needsYou'), 'Потрібні ви');
  assert.equal(text('uk', 'agent', 'codex'), 'Агент: codex');
  assert.equal(text('en', 'showAll', 7), 'Show all (7)');
  assert.equal(statusText('en', 'blocked'), 'blocked');
  assert.equal(statusText('uk', 'done'), 'завершена');
  assert.equal(statusText('en', 'toString'), 'toString');
  assert.deepEqual(reasonText('en', { reason: 'blocked', message: null }), {
    label: 'Remove the block',
    message: 'No reason is recorded.',
  });
  assert.deepEqual(reasonText('en', { reason: 'question', message: 'Which color?' }), {
    label: 'Answer the question',
    message: 'Which color?',
  });
  for (const reason of ['accept', 'question', 'blocked', 'claim_expired', 'claim_unreadable']) {
    for (const lang of ['en', 'uk']) assert.notEqual(text(lang, reason), reason);
  }
});

test('cards are grouped by the column of the server, in order', () => {
  const groups = groupCards([card('a', 'next'), card('b', 'needs_you'), card('c', 'next')]);
  assert.deepEqual(groups.next.map((c) => c.id), ['a', 'c']);
  assert.deepEqual(groups.needsYou.map((c) => c.id), ['b']);
});

test('next shows five cards until asked; backlog and done start collapsed', () => {
  const cards = Array.from({ length: 7 }, (_, i) => card(`n${i}`, 'next'));
  cards.push(card('b', 'backlog'), card('d', 'done'));
  const first = sections(cards);
  assert.equal(NEXT_LIMIT, 5);
  assert.deepEqual([first.next.total, first.next.cards.length], [7, 5]);
  assert.equal(first.next.cards[0].id, 'n0');
  assert.deepEqual([first.backlog.total, first.backlog.cards.length], [1, 0]);
  assert.deepEqual([first.done.total, first.done.cards.length], [1, 0]);
  assert.equal(sections(cards, { showAllNext: true }).next.cards.length, 7);
  assert.equal(sections(cards, { showBacklog: true }).backlog.cards.length, 1);
  assert.equal(sections(cards, { showDone: true }).done.cards.length, 1);
  const found = sections(cards, { query: 'title' });
  assert.equal(found.searching, true);
  assert.equal(found.next.cards.length, 7);
  assert.equal(found.backlog.cards.length, 1);
  assert.equal(found.done.cards.length, 1);
});

test('search covers id, title, summary, worktree and note in any case', () => {
  const subject = card('T-WF-1', 'next', {
    title: 'Дошка задач',
    summary: 'Read only',
    worktree: 'feat/board',
    claim: { agent: 'Codex', worktree: 'other-tree', note: 'Waiting for colors' },
  });
  for (const query of ['t-wf', 'ДОШКА', 'read ONLY', 'feat/', 'other-tree', 'codex', 'colors', '  ']) {
    assert.ok(matches(subject, query), query);
  }
  assert.ok(!matches(subject, 'missing'));
});

test('last check and blockers', () => {
  assert.equal(lastCheck(card('a', 'next')), '');
  assert.equal(lastCheck(card('a', 'in_progress', { claim: { checks: ['one', 'two'] } })), 'two');
  const blocked = card('a', 'backlog', {
    blockers: [{ id: 'T-1', reason: 'open' }, { id: 'T-2', reason: 'missing' }],
  });
  assert.deepEqual(blockerTexts('en', blocked, new Map([['T-1', 'First']])), [
    'First (T-1) — not finished',
    'T-2 — no card',
  ]);
});

test('only visible changes count', () => {
  const snapshot = { generatedAt: 'a', complete: true, cards: [card('a', 'next')] };
  const shown = signature(snapshot, null);
  assert.ok(!changed(shown, { ...snapshot, generatedAt: 'b' }, null));
  assert.ok(changed(shown, { ...snapshot, cards: [card('a', 'done')] }, null));
  assert.ok(changed(shown, snapshot, 'broken'));
  assert.ok(changed('', snapshot, null));
});

test('assets load nothing remote and hold no inline code or HTML injection', () => {
  for (const name of ['index.html', 'board.css', 'board.js', 'view.js']) {
    const source = readFileSync(new URL(`../src/board/assets/${name}`, import.meta.url), 'utf8');
    assert.doesNotMatch(source, /https?:\/\//i, name);
    assert.doesNotMatch(source, /innerHTML|outerHTML|insertAdjacentHTML|document\.write/, name);
    if (name === 'index.html') {
      assert.doesNotMatch(source, /\son[a-z]+\s*=/i, name);
      assert.doesNotMatch(source, /<style|\sstyle\s*=|<script(?![^>]*\ssrc=)/i, name);
    }
  }
});
