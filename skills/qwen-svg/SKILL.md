---
name: qwen-svg
description: Create or edit SVG vector images - icons, app resources, book illustrations, diagrams and simple scenes. Use when the user asks for qwen-svg, a vector image, an SVG icon or an illustration. Written so that any code-capable model, including a small local one, can follow it.
metadata:
  version: "2.0.0-alpha.3"
---

# Skill: SVG vector images (`/qwen-svg`)

You draw by writing SVG code. Choose **one** recipe and ignore the other two. Check from top to bottom and take the first match:

1. The request lists steps or named parts, or asks for arrows: **Recipe A, diagram**. This is true even if the user calls it a picture or an illustration.
2. The request asks for an icon, a button or a symbol: **Recipe B, icon**.
3. Anything else: **Recipe C, illustration**.

Then follow the rules at the end.

## Recipe A: diagram

1. Write down the steps and count them. Call this number N. The largest N is 9.
2. Copy the code below. Keep blocks `step-1` to `step-N` and delete the rest.
3. Replace each `LABEL` with a step name from the request. Shorten names longer than 14 letters.
4. Set HEIGHT in both places: 170 for N = 2-3, 320 for N = 4-6, 470 for N = 7-9.

Do not change any other number. Do not add arrows, icons or shapes: each block already contains the arrow that leads to it.

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 740 HEIGHT">
<title>TITLE</title>
<rect id="background" width="740" height="HEIGHT" fill="#fbfaf5"/>
<g id="step-1">
  <rect x="40" y="40" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="130" y="91" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 1</text>
</g>
<g id="step-2">
  <path d="M220 85H268" stroke="#202a37" stroke-width="2"/><path d="M280 85L268 79V91Z" fill="#202a37"/>
  <rect x="280" y="40" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="370" y="91" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 2</text>
</g>
<g id="step-3">
  <path d="M460 85H508" stroke="#202a37" stroke-width="2"/><path d="M520 85L508 79V91Z" fill="#202a37"/>
  <rect x="520" y="40" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="610" y="91" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 3</text>
</g>
<g id="step-4">
  <path d="M610 130V178" stroke="#202a37" stroke-width="2"/><path d="M610 190L604 178H616Z" fill="#202a37"/>
  <rect x="520" y="190" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="610" y="241" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 4</text>
</g>
<g id="step-5">
  <path d="M520 235H472" stroke="#202a37" stroke-width="2"/><path d="M460 235L472 229V241Z" fill="#202a37"/>
  <rect x="280" y="190" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="370" y="241" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 5</text>
</g>
<g id="step-6">
  <path d="M280 235H232" stroke="#202a37" stroke-width="2"/><path d="M220 235L232 229V241Z" fill="#202a37"/>
  <rect x="40" y="190" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="130" y="241" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 6</text>
</g>
<g id="step-7">
  <path d="M130 280V328" stroke="#202a37" stroke-width="2"/><path d="M130 340L124 328H136Z" fill="#202a37"/>
  <rect x="40" y="340" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="130" y="391" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 7</text>
</g>
<g id="step-8">
  <path d="M220 385H268" stroke="#202a37" stroke-width="2"/><path d="M280 385L268 379V391Z" fill="#202a37"/>
  <rect x="280" y="340" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="370" y="391" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 8</text>
</g>
<g id="step-9">
  <path d="M460 385H508" stroke="#202a37" stroke-width="2"/><path d="M520 385L508 379V391Z" fill="#202a37"/>
  <rect x="520" y="340" width="180" height="90" rx="8" fill="#e3ebf3" stroke="#184e88" stroke-width="2"/>
  <text x="610" y="391" text-anchor="middle" font-family="Arial, sans-serif" font-size="18" fill="#202a37">LABEL 9</text>
</g>
</svg>
```

## Recipe B: icon

Copy this file. Replace SHAPES with shapes from the table:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <title>TITLE</title>
  <g fill="none" stroke="#202a37" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    SHAPES
  </g>
</svg>
```

| Object | SHAPES |
| --- | --- |
| house, home | `<path d="M3 11L12 3L21 11"/><path d="M5 10V21H19V10"/><path d="M10 21V14H14V21"/>` |
| lock, closed lock, password | `<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7A4 4 0 0 1 16 7V11"/>` |
| envelope, mail, letter, message | `<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 7L12 14L21 7"/>` |
| user, person, profile | `<circle cx="12" cy="8" r="4"/><path d="M4 21A8 8 0 0 1 20 21"/>` |
| search, magnifier | `<circle cx="11" cy="11" r="7"/><path d="M16 16L21 21"/>` |
| file, document, page | `<path d="M6 3H14L18 7V21H6Z"/><path d="M14 3V7H18"/>` |
| cart, basket, shop | `<path d="M2 4H5L8 15H18L21 7H6"/><circle cx="9" cy="20" r="1"/><circle cx="17" cy="20" r="1"/>` |
| done, success, check | `<circle cx="12" cy="12" r="9"/><path d="M8 12L11 15L16 9"/>` |
| close, cancel, delete | `<path d="M5 5L19 19"/><path d="M19 5L5 19"/>` |
| add, plus | `<path d="M12 4V20"/><path d="M4 12H20"/>` |
| download, save | `<path d="M12 3V15"/><path d="M7 10L12 15L17 10"/><path d="M4 21H20"/>` |
| time, clock | `<circle cx="12" cy="12" r="9"/><path d="M12 7V12L15 14"/>` |
| chart, statistics | `<path d="M4 4V20H20"/><path d="M8 16V12"/><path d="M12 16V8"/><path d="M16 16V10"/>` |

If the object is in the table, copy its shapes exactly. If it is not, draw 1-3 simple shapes that make it recognizable:

- Keep all numbers between 3 and 21, and center the shapes on x = 12.
- Mirror the left and right sides. Shapes may touch, but must not cross each other.
- Use no text and as few lines as possible.

## Recipe C: illustration

Start from this file:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 600">
  <title>TITLE</title>
  <rect id="background" width="800" height="600" fill="#e3ebf3"/>
  <rect id="ground" y="440" width="800" height="160" fill="#4f8a5b"/>
</svg>
```

1. List the objects from the request. Draw only them, plus the sky and the ground if the scene is outdoors.
2. Objects that stand end exactly at y = 440. Flying objects are between y = 80 and y = 300.
3. Give the main object the largest size. Keep the objects apart and at least 20 units from the edge.
4. Draw far objects first and near objects last.
5. Put each object in its own `<g id="...">`. Build it from 2-6 simple shapes, then add one lighter shape for light. Example of a tree that stands on the ground:

```svg
<g id="tree">
  <rect x="390" y="340" width="20" height="100" fill="#6b4a2f"/>
  <circle cx="400" cy="280" r="80" fill="#4f8a5b"/>
  <circle cx="375" cy="255" r="35" fill="#6fa77a"/>
</g>
```

## Rules for all recipes

1. Use only `svg`, `title`, `desc`, `defs`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `text`, `linearGradient`, `radialGradient` and `stop`.
2. Write colors as attributes, such as `fill="#184e88"`. Do not use `<style>`, CSS, scripts, filters, embedded images or links to other files.
3. A line or an open path needs `stroke`, and `fill="none"` if it has a bend.
4. Do not write comments (`<!-- -->`) or your thoughts in the code. Close every tag. In text, write `&amp;` for `&` and `&lt;` for `<`.
5. Give each `id` a different name.
6. Write the title and all labels in the language of the request. Do not translate them.
7. Prefer simple shapes in the right place over many details.

Colors, unless the user gives others: background `#fbfaf5`, light blue `#e3ebf3`, white `#ffffff`, dark `#202a37`, gray `#526170`, blue `#184e88`, red `#a82d3a`, yellow `#e0b040`, green `#4f8a5b`, brown `#6b4a2f`. Put dark text on light colors and white text on blue.

Before you answer, check that every object or step from the request is there, that nothing else was added, and that the file ends with `</svg>`.

If you cannot write files, answer with one complete `svg` code block and nothing else. If you can, save the file in the project's asset folder. Do not overwrite an existing picture without permission.

---

## Extra: only for agents with tools

- Look for a style guide or existing pictures in the project first, and reuse their colors, line widths and fonts.
- Parse the file with an XML parser, render it, and look at the result. If you cannot render it, say so.
- Keep this static SVG as the master. Make PNG, PDF and other formats from it.
- **Book:** `printed text size = font-size x printed width / viewBox width`. Keep it at 7 pt or more. Check the picture in grayscale. Put the caption in the book, not in the picture.
- **Other diagrams:** the narrow layout keeps text readable in a book. You may leave the recipe for a tree, a cycle, a wide screen or a custom size. Keep the box size and the 60-unit gaps.
- **Print and logos:** convert text to paths in a copy, for example with Inkscape.
- **Android:** [Vector Asset Studio](https://developer.android.com/studio/write/vector-asset-studio) does not import text, filters or dashed lines.
- **Several SVGs inlined in one web page:** start each id with the file name, so ids do not collide.
- **An SVG from someone else:** read it before opening it, because it can contain scripts.
- This skill does not call the Qwen-SVG model. On 2026-12-29 that model had no public weights or API.
