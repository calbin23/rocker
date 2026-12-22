// What is being explained: shared by the terms on screen, their popover and the glossary panel.
import type { Here, TermId } from './glossary';

const KEY = 'roker-gto.explain.v1';

/** Where a popover goes if there is room: beside the term, or above it where that would hide its neighbours. */
export type Side = 'left' | 'right' | 'above';
interface Tip {
  id: TermId;
  seat: number | null;
  side: Side;
  x: number; // the term on screen
  top: number;
  bottom: number;
  left: number; // what the popover goes beside: the term, or the block around it
  right: number;
}

function load(): boolean {
  try {
    return localStorage.getItem(KEY) !== 'off';
  } catch {
    return true;
  }
}

export const help = $state({
  explain: load(), // terms are underlined and explained when pointed at
  tip: null as Tip | null,
  panel: false, // the glossary is open
  entry: null as { id: TermId } | null, // the entry to show in it
  here: { node: null, status: null } as Here, // what the examples are about: set by the page on screen
});

export function setExplain(on: boolean): void {
  help.explain = on;
  closeTip();
  try {
    localStorage.setItem(KEY, on ? 'on' : 'off');
  } catch {
    /* not remembered */
  }
}

let timer: ReturnType<typeof setTimeout> | undefined;

/**
 * The mouse is on a term. Waits a little, so that crossing the screen opens nothing. Inside an
 * element marked data-beside, the popover goes beside that whole element and leaves it readable.
 */
export function showTip(id: TermId, seat: number | null, side: Side, el: HTMLElement): void {
  clearTimeout(timer);
  timer = setTimeout(() => {
    const { x, top, bottom } = el.getBoundingClientRect();
    const { left, right } = (el.closest('[data-beside]') ?? el).getBoundingClientRect();
    help.tip = { id, seat, side, x, top, bottom, left, right };
  }, 300);
}

/** The mouse left the term or its popover. Waits too: it may be on its way from one to the other. */
export function leaveTip(): void {
  clearTimeout(timer);
  timer = setTimeout(closeTip, 300);
}

export function keepTip(): void {
  clearTimeout(timer);
}

export function closeTip(): void {
  clearTimeout(timer);
  help.tip = null;
}

/** Opens the glossary, at an entry if one is given. */
export function openGlossary(id?: TermId): void {
  closeTip();
  help.panel = true;
  help.entry = id ? { id } : null;
}
