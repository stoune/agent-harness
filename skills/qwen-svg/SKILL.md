---
name: qwen-svg
description: Create or edit SVG vector images - icons, app resources, book illustrations, diagrams and simple scenes. Use when the user asks for qwen-svg, a vector image, an SVG icon or an illustration. Written so that any code-capable model, including a small local one, can follow it.
metadata:
  version: "2.0.0-alpha.2"
---

# Skill: SVG vector images (`/qwen-svg`)

You draw by writing SVG code. Follow the steps in order.

## Step 1. Pick the type

| Type | viewBox | Limit |
| --- | --- | --- |
| Icon | `0 0 24 24` | 1-5 shapes, no text |
| Diagram | see step 3 | 2-9 steps, short labels |
| Illustration | `0 0 800 600` | 10-40 shapes |

If the request lists steps, or asks for arrows between named things, the type is Diagram, even if the user calls it an illustration.

For an icon or an illustration, use another size if the user gives one.

## Step 2. Pick the colors

Use the user's colors. If there are none, use only these:

- background `#fbfaf5`, light fill `#e3ebf3`, white `#ffffff`
- dark lines and text `#202a37`, gray text `#526170`
- main color `#184e88`, accent `#a82d3a`, yellow `#e0b040`, green `#4f8a5b`

Text must contrast with its background: dark text on a light fill, white text on `#184e88`.

## Step 3. Plan the positions

Before writing code, decide x, y, width and height of each object.

- Use whole numbers. In diagrams, use multiples of 10.
- Keep everything at least 20 units from the canvas edge (2 units in an icon).
- Outside diagrams, text width is about `number of letters x font-size x 0.6`. If it does not fit, shorten it.
- Draw only what the user asked for. Do not add empty rectangles, bars or other decoration.
- Things drawn later cover things drawn earlier. Order: background, far objects, near objects, arrows, text.

**Diagram layout.** Do not plan positions. Count the steps in the request. Call this number N. Use the ready blocks from step 4: the first N blocks and no more. The canvas width is always 740. The height is 170 for N = 2-3, 320 for N = 4-6 and 470 for N = 7-9.

**Icon layout.** Name the 1-3 parts that make the object recognizable. Center them on x = 12. Mirror the left and right sides. Parts may touch, but must not cross each other. Use as few lines as possible.

**Illustration layout.** Choose the ground line first, for example y = 440. Far objects are smaller and stand on that line. Flying objects are above it, between y = 80 and y = 300. Give the main object the largest size and keep it away from the others.

## Step 4. Write the code

Start from this frame:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 600">
  <title>Short name of the picture</title>
  <rect id="background" width="800" height="600" fill="#fbfaf5"/>
</svg>
```

Put one `<g id="...">` for each object before `</svg>`. Use your own width and height in both places. An icon has no background `<rect>`.

Diagram. Copy blocks `step-1` to `step-N`. Change only the `LABEL` texts. Do not change any number. Each block already contains the arrow that leads to it, so add no arrows:

```svg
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
```

If a label is longer than 14 letters, shorten it.

Icon. All shapes share one line style. Copy this frame and replace the shapes inside `<g>`:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <title>Home</title>
  <g fill="none" stroke="#202a37" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    <path d="M3 11L12 3L21 11"/>
    <path d="M5 10V21H19V10"/>
    <path d="M10 21V14H14V21"/>
  </g>
</svg>
```

More icons in the same frame. Start from the closest one:

```svg
<!-- lock --> <rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7A4 4 0 0 1 16 7V11"/>
<!-- mail --> <rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 7L12 14L21 7"/>
<!-- user --> <circle cx="12" cy="8" r="4"/><path d="M4 21A8 8 0 0 1 20 21"/>
<!-- search --> <circle cx="11" cy="11" r="7"/><path d="M16 16L21 21"/>
<!-- file --> <path d="M6 3H14L18 7V21H6Z"/><path d="M14 3V7H18"/>
<!-- check --> <circle cx="12" cy="12" r="9"/><path d="M8 12L11 15L16 9"/>
<!-- download --> <path d="M12 3V15"/><path d="M7 10L12 15L17 10"/><path d="M4 21H20"/>
```

Illustration. Build each object from simple shapes, then add one lighter or darker shape for light:

```svg
<g id="tree">
  <rect x="390" y="380" width="20" height="100" fill="#6b4a2f"/>
  <circle cx="400" cy="320" r="80" fill="#4f8a5b"/>
  <circle cx="375" cy="295" r="35" fill="#6fa77a"/>
</g>
```

Objects must stand on something: the bottom of an object equals the top of the ground.

## Step 5. Follow these rules

1. Use only `svg`, `title`, `desc`, `defs`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `text`, `linearGradient`, `radialGradient` and `stop`.
2. Write colors as attributes, such as `fill="#184e88"`. Do not use `<style>`, CSS, scripts, filters, embedded images or links to other files.
3. A line or an open path needs `stroke`, and `fill="none"` if it has a bend.
4. Do not write comments (`<!-- -->`) or your thoughts in the code. Close every tag. In text, write `&amp;` for `&` and `&lt;` for `<`.
5. Give each `id` a different name.
6. Write labels in the user's language. Use a font size of 16 or more in diagrams.
7. Prefer simple shapes in the right place over many details.

## Step 6. Check and answer

Go through the code once and fix what fails:

- Does each object from the request appear, with the right label? Is anything there that nobody asked for?
- Is each object inside the viewBox?
- Does any text leave its box or touch other text?
- Diagram: is the number of blocks equal to the number of steps in the request?
- Does the file end with `</svg>`?

If you cannot write files, answer with one complete `svg` code block and nothing else. If you can, save the file in the project's asset folder. Do not overwrite an existing picture without permission.

---

## Extra: only for agents with tools

- Look for a style guide or existing pictures in the project first, and reuse their colors, line widths and fonts.
- Parse the file with an XML parser, render it, and look at the result. If you cannot render it, say so.
- Keep this static SVG as the master. Make PNG, PDF and other formats from it.
- **Book:** `printed text size = font-size x printed width / viewBox width`. Keep it at 7 pt or more. Check the picture in grayscale. Put the caption in the book, not in the picture.
- **Other diagrams:** the narrow layout keeps text readable in a book. For a tree, a cycle or a wide screen, keep the box size and the 60-unit gaps, and choose other places.
- **Print and logos:** convert text to paths in a copy, for example with Inkscape.
- **Android:** [Vector Asset Studio](https://developer.android.com/studio/write/vector-asset-studio) does not import text, filters or dashed lines.
- **Several SVGs inlined in one web page:** start each id with the file name, so ids do not collide.
- **An SVG from someone else:** read it before opening it, because it can contain scripts.
- This skill does not call the Qwen-SVG model. On 2026-12-29 that model had no public weights or API.
