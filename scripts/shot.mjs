// Takes one screenshot after the graph has rendered. Env: SHOT (output path).
import { scratch } from "./scratch.mjs";
export default async function (d) {
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 30000, "graph rows");
  await d.sleep(600);
  const out = process.env.SHOT || scratch("shots", "main.png");
  await d.screenshot(out);
  console.log("saved", out);
}
