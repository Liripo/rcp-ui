import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { copyFile, mkdir, readdir, stat, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { checkReleaseVersion } from "./check-release-version.mjs";

const platforms = {
  "windows-x64": "-setup.exe",
  "macos-arm64": ".dmg",
  "macos-x64": ".dmg",
};

async function filesIn(directory) {
  const paths = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) paths.push(...await filesIn(path));
    else if (entry.isFile()) paths.push(path);
  }
  return paths;
}

export async function prepareReleaseAssets(packages, output, version) {
  checkReleaseVersion(`v${version}`, version);
  const artifactNames = Object.keys(platforms).map(platform => `rcp-ui-${platform}`);
  for (const entry of await readdir(packages, { withFileTypes: true })) {
    if (entry.name.startsWith("rcp-ui-") && !artifactNames.includes(entry.name)) {
      throw new Error(`Unexpected platform artifact: ${entry.name}`);
    }
  }
  const installers = [];
  for (const [platform, extension] of Object.entries(platforms)) {
    const name = `rcp-ui-${version}-${platform}${extension}`;
    const matches = (await filesIn(join(packages, `rcp-ui-${platform}`))).filter(path => basename(path) === name);
    if (matches.length !== 1) throw new Error(`Expected one ${platform} installer named ${name}, found ${matches.length}.`);
    if ((await stat(matches[0])).size === 0) throw new Error(`Installer is empty: ${name}`);
    installers.push({ source: matches[0], name });
  }
  await mkdir(output, { recursive: true });
  if ((await readdir(output)).length !== 0) throw new Error("Release output directory must be empty.");
  const checksums = [];
  for (const { source, name } of installers) {
    const destination = join(output, name);
    await copyFile(source, destination);
    const hash = createHash("sha256");
    for await (const chunk of createReadStream(destination)) hash.update(chunk);
    checksums.push(`${hash.digest("hex")}  ${name}`);
  }
  await writeFile(join(output, "SHA256SUMS.txt"), `${checksums.join("\n")}\n`);
  return installers.map(installer => installer.name);
}

if (import.meta.main) {
  const { RELEASE_PACKAGES: packages, RELEASE_ASSETS: output, RELEASE_VERSION: version } = process.env;
  if (!packages || !output || !version) throw new Error("RELEASE_PACKAGES, RELEASE_ASSETS and RELEASE_VERSION are required.");
  const names = await prepareReleaseAssets(packages, output, version);
  console.log(`Prepared ${names.length} installers and SHA256SUMS.txt in ${output}`);
}
