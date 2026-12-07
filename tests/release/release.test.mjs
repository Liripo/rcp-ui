import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import test from "node:test";
import { checkReleaseVersion } from "../../.github/scripts/check-release-version.mjs";
import { prepareReleaseAssets } from "../../.github/scripts/prepare-release-assets.mjs";

test("release tag matches the application version and identifies prereleases", () => {
  assert.deepEqual(checkReleaseVersion("v0.1.0", "0.1.0"), { tag: "v0.1.0", version: "0.1.0", prerelease: false });
  assert.equal(checkReleaseVersion("v0.2.0-rc.1", "0.2.0-rc.1").prerelease, true);
  assert.throws(() => checkReleaseVersion("v0.2.0", "0.1.0"), /nsh.json has version/);
  for (const tag of ["main", "v01.0.0", "v1.0", "v1.0.0-01", "v1.0.0-rc..1", "v1.0.0\n"]) {
    assert.throws(() => checkReleaseVersion(tag, tag.slice(1)), /Release tags must use/);
  }
});

async function fixture(run) {
  const root = await mkdtemp(join(tmpdir(), "rcp-ui-release-"));
  const packages = join(root, "packages");
  const output = join(root, "release");
  const installers = {
    "windows-x64": "rcp-ui-0.1.0-windows-x64-setup.exe",
    "macos-arm64": "rcp-ui-0.1.0-macos-arm64.dmg",
    "macos-x64": "rcp-ui-0.1.0-macos-x64.dmg",
  };
  try {
    for (const [platform, name] of Object.entries(installers)) {
      const directory = join(packages, `rcp-ui-${platform}`, "nested");
      await mkdir(directory, { recursive: true });
      await writeFile(join(directory, name), name);
    }
    await run({ packages, output, installers });
  } finally {
    assert.equal(dirname(root), resolve(tmpdir()));
    assert.ok(basename(root).startsWith("rcp-ui-release-"));
    await rm(root, { recursive: true, force: true });
  }
}

test("collects only the three Windows and macOS installers with correct SHA-256 hashes", () => fixture(async ({ packages, output, installers }) => {
  await writeFile(join(packages, "rcp-ui-macos-arm64", "old-installer.pkg"), "old package");
  const names = await prepareReleaseAssets(packages, output, "0.1.0");
  assert.deepEqual(names, Object.values(installers));
  assert.equal((await readdir(output)).length, 4);
  const sums = await readFile(join(output, "SHA256SUMS.txt"), "utf8");
  for (const name of names) {
    assert.equal(await readFile(join(output, name), "utf8"), name);
    assert.ok(sums.includes(`${createHash("sha256").update(name).digest("hex")}  ${name}\n`));
  }
  await assert.rejects(prepareReleaseAssets(packages, output, "0.1.0"), /must be empty/);
}));

test("rejects missing, duplicate, empty and wrong-version installers before collecting assets", async () => {
  for (const problem of ["missing", "duplicate", "empty", "wrong-version"]) {
    await fixture(async ({ packages, output, installers }) => {
      const name = installers["macos-arm64"];
      const directory = join(packages, "rcp-ui-macos-arm64");
      const source = join(directory, "nested", name);
      if (problem === "missing" || problem === "wrong-version") await rm(source);
      if (problem === "wrong-version") await writeFile(join(directory, name.replace("0.1.0", "0.2.0")), "wrong version");
      if (problem === "duplicate") await writeFile(join(directory, name), "duplicate");
      if (problem === "empty") await writeFile(source, "");
      await assert.rejects(prepareReleaseAssets(packages, output, "0.1.0"), /Expected one|Installer is empty/);
      await assert.rejects(readdir(output), { code: "ENOENT" });
    });
  }
});

test("rejects Linux artifacts", () => fixture(async ({ packages, output }) => {
  await mkdir(join(packages, "rcp-ui-linux-x64"));
  await assert.rejects(prepareReleaseAssets(packages, output, "0.1.0"), /Unexpected platform artifact: rcp-ui-linux-x64/);
}));
