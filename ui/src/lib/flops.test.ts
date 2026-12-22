import { expect, test } from 'vitest';
import { splitCards } from './cards';
import { compareFlops, flopHigh, flopTextures, sortFlop } from './flops';

const textures = (flop: string) => flopTextures(splitCards(flop));

test('textures', () => {
  expect(textures('Ks7h2d')).toEqual(['Rainbow']);
  expect(textures('Ks7s2d')).toEqual(['Two-tone']);
  expect(textures('Kh7h2h')).toEqual(['Monotone']);
  expect(textures('KsKh2d')).toEqual(['Rainbow', 'Paired']);
  expect(textures('KsKhKd')).toEqual(['Rainbow', 'Trips']);
  expect(textures('9s7h5d')).toEqual(['Rainbow', 'Connected']);
  // The ace makes a wheel, but does not go around the corner.
  expect(textures('As4h2d')).toEqual(['Rainbow', 'Connected']);
  expect(textures('AsKh2d')).toEqual(['Rainbow']);
});

test('high cards come first', () => {
  expect(sortFlop(['2d', 'As', 'Kh'])).toEqual(['As', 'Kh', '2d']);
  expect(sortFlop(['2c', '2s', 'Kh'])).toEqual(['Kh', '2s', '2c']);
  expect(flopHigh(['2d', 'Ts', '3h'])).toBe('Ten');
  expect(flopHigh(['2d', '8s', '3h'])).toBe('Nine or lower');
  const flops = ['7s6h5d', 'AsKhQd', 'AsKh2d'].map(splitCards);
  expect(flops.sort(compareFlops).map((f) => f.join(''))).toEqual(['AsKhQd', 'AsKh2d', '7s6h5d']);
});
