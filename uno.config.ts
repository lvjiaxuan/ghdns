import { defineConfig } from "unocss"
import presetAnimations from "unocss-preset-animations"
import { presetShadcn } from "unocss-preset-shadcn"
import presetWind3 from "@unocss/preset-wind3"

export default defineConfig({
  presets: [
    presetWind3(),
    presetAnimations(),
    presetShadcn({
      // 主题色由 src/index.css 中的 CSS 变量提供，这里只需一个基准色名
      color: "neutral",
      darkSelector: ".dark",
    }),
  ],
  content: {
    pipeline: {
      include: [
        /\.(vue|svelte|[jt]sx|mdx?|astro|elm|php|phtml|html)($|\?)/,
        "(components|src)/**/*.{js,ts}",
      ],
    },
  },
})
