import { expect, test } from 'vitest';
import { DECK, cellName, classCombos, dealRandom, gridClasses, setTerms, splitCards } from './cards';

test('pairs lie on the diagonal and suited hands above it', () => {
  expect(cellName(0, 0)).toBe('AA');
  expect(cellName(0, 1)).toBe('AKs');
  expect(cellName(1, 0)).toBe('AKo');
  expect(cellName(12, 12)).toBe('22');
});

test('every class has one cell, however the solver numbers them', () => {
  const classes = Array.from({ length: 169 }, (_, i) => cellName(Math.floor(i / 13), i % 13)).reverse();
  setTerms({ combos: ['AhAs', 'AdAc'], classes, combo_class: [168, 168], made: [], draws: [] });
  const cells = gridClasses();
  expect(new Set(cells).size).toBe(169);
  expect(classes[cells[1]]).toBe('AKs');
  expect(classCombos[168]).toEqual([0, 1]);
});

test('cards are found in all ways of writing them', () => {
  expect(splitCards('Qs7h2d')).toEqual(['Qs', '7h', '2d']);
  expect(splitCards(' qS, 7H-tc ')).toEqual(['Qs', '7h', 'Tc']);
  expect(splitCards('1s Xh')).toEqual([]);
});

test('no card is dealt twice', () => {
  expect(new Set(DECK).size).toBe(52);
  const dead = DECK.slice(0, 44);
  const dealt = dealRandom(8, dead, () => 0.999);
  expect([...dealt].sort()).toEqual(DECK.slice(44).sort());
});
