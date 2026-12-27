import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { WorkspaceModeSwitch } from "./WorkspaceModeSwitch";

test("workspace modes stay in order and only the other mode is a link", () => {
  const native = renderToStaticMarkup(<WorkspaceModeSwitch mode="native" />);
  const herdr = renderToStaticMarkup(
    <WorkspaceModeSwitch mode="herdr" nodeHome={null} />,
  );
  for (const html of [native, herdr]) {
    expect(html).toContain('aria-label="Workspace mode"');
    expect(html.indexOf("Native Chat")).toBeLessThan(html.indexOf("Herdr"));
    expect(html.match(/<a /g)).toHaveLength(1);
    expect(html.match(/aria-current="page"/g)).toHaveLength(1);
  }
  expect(native).toMatch(/<a href="\/\?herdr=1">.*Herdr<\/a>/);
  expect(herdr).toMatch(/<a href="\/">.*Native Chat<\/a>/);
});

test("the switch on a node opens Native Chat on its home", () => {
  const html = renderToStaticMarkup(
    <WorkspaceModeSwitch mode="herdr" nodeHome="https://home.example" />,
  );
  expect(html).toContain('href="https://home.example/?stay=home"');
});
