import { appendFileSync, readFileSync } from "node:fs";

export function checkReleaseVersion(tag, appVersion) {
  const match = /^v(?<version>(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-(?<prerelease>[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?)$/.exec(tag);
  if (!match || match[0] !== tag || match.groups.prerelease?.split(".").some(id => /^0\d+$/.test(id))) {
    throw new Error("Release tags must use vMAJOR.MINOR.PATCH, optionally with a valid prerelease suffix.");
  }
  const { version, prerelease } = match.groups;
  if (version !== appVersion) {
    throw new Error(`nsh.json has version ${appVersion}; tag ${tag} requires ${version}.`);
  }
  return { tag, version, prerelease: Boolean(prerelease) };
}

if (import.meta.main) {
  const app = JSON.parse(readFileSync("nsh.json", "utf8"));
  const release = checkReleaseVersion(process.env.RELEASE_TAG ?? "", app.version);
  const output = Object.entries(release).map(([key, value]) => `${key}=${value}\n`).join("");
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, output);
  process.stdout.write(output);
}
