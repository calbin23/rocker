import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

// The components were written for an earlier Svelte 5: they use two forms that still work but have successors.
const OLD_FORMS = ['class_directive_deprecated', 'const_tag_deprecated'];

export default {
  preprocess: vitePreprocess(),
  compilerOptions: { runes: true, warningFilter: (w) => !OLD_FORMS.includes(w.code) },
};
