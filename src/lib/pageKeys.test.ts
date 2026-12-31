/// <reference types="vite/client" />
import { expect, test } from "vitest";
import source from "../components/ProjectView.tsx?raw";

// React can leave old copies on the page when two siblings share a key, and static markup does not show it
test("the folder note and the chat, side by side on a project's page, have different keys", () => {
  const key = (name: string) => source.match(new RegExp(`<${name} key=(\\{.*?\\}) `))?.[1];
  expect(key("FolderNote")).toBeDefined();
  expect(key("ProjectChat")).toBeDefined();
  expect(key("FolderNote")).not.toBe(key("ProjectChat"));
});
