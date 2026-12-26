import { expect, test } from "bun:test";
import { projectsUrl, terminalWorkspace } from "./workspaceRoute";

test("home, login, and conversation links open projects by default", () => {
  for (const search of ["", "?token=abc", "?chat=id", "?herdr=0"]) {
    expect(terminalWorkspace({ search, hash: "" }, null)).toBe(false);
  }
  expect(projectsUrl(null)).toBe("/");
});

test("the explicit terminal URL and existing notification links open the terminal workspace", () => {
  expect(terminalWorkspace(new URL("https://host/?herdr=1"), null)).toBe(true);
  for (const kind of ["work", "task", "review"]) {
    const page = new URL("https://host/#roamgate-" + kind + "=id");
    expect(terminalWorkspace(page, null)).toBe(true);
  }
});

test("a node returns to projects on its home without a redirect loop", () => {
  const home = "https://home.example";
  expect(terminalWorkspace(new URL("https://node.example/"), home)).toBe(true);
  const target = projectsUrl(home);
  expect(target).toBe(home + "/?stay=home");
  expect(terminalWorkspace(new URL(target), null)).toBe(false);
});
