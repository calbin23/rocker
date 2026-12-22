// Dark or light: what the system prefers, until somebody chooses.

export type Name = 'dark' | 'light';

const KEY = 'theme';
const system = matchMedia('(prefers-color-scheme: light)');

class Theme {
  name = $state<Name>('dark');

  constructor() {
    const saved = localStorage.getItem(KEY);
    this.show(saved === 'dark' || saved === 'light' ? saved : system.matches ? 'light' : 'dark');
    system.addEventListener('change', () => {
      if (!localStorage.getItem(KEY)) this.show(system.matches ? 'light' : 'dark');
    });
  }

  private show(name: Name) {
    this.name = name;
    document.documentElement.dataset.theme = name;
  }

  choose(name: Name) {
    localStorage.setItem(KEY, name);
    this.show(name);
  }
}

export const theme = new Theme();
