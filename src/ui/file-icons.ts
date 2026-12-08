import type { TranslationKey } from "nsh/i18n";
import { colorScheme } from "nsh";
import { File, Folder, Settings, type IconNode } from "./vendor/ui/lib/icons";

type Tone = "neutral" | "folder" | "blue" | "purple" | "green" | "red" | "teal";
const palette = {
  light: {
    neutral: "#596579",
    folder: "#926100",
    blue: "#245CBD",
    purple: "#7842B5",
    green: "#2B704C",
    red: "#AD4344",
    teal: "#17737B",
    selection: "#E1ECFB",
  },
  dark: {
    neutral: "#ABB5C4",
    folder: "#E7B94F",
    blue: "#8EBAFF",
    purple: "#C6A0F2",
    green: "#84CAA0",
    red: "#F39997",
    teal: "#78CAD0",
    selection: "#223954",
  },
};
export const filePalette = () =>
  colorScheme() === "dark" ? palette.dark : palette.light;

// Original 24-point outlines, drawn with the same rounded strokes as the toolbar.
const line = (d: string): IconNode => [["path", { d }]];
const markdown = line(
  "M2 5.5h20v13H2z M5 15V9l3 3.5L11 9v6 M16.5 9v6m-2.5-2.5 2.5 2.5 2.5-2.5",
);
const video = line(
  "M3 9h18v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z M3 9l-.7-4 17.8-3 .7 4z M7 4l3 3m3-4 3 3 M10 12l5 3-5 3z",
);
const sound = line(
  "M9 17V6l11-3v12 M9 9l11-3 M9 17c0 4-6.5 5-6.5 1.5S9 14 9 17z M20 15c0 4-6.5 5-6.5 1.5S20 12 20 15z",
);
const picture: IconNode = [
  ["rect", { x: 3, y: 3, width: 18, height: 18, rx: 2 }],
  ["circle", { cx: 8, cy: 8, r: 1.5 }],
  ["path", { d: "m3 17 5-5 4 4 4-6 5 7" }],
];
const archive = line("M3 4h18v5H3z M5 9v11h14V9 M10 13h4");
const textFile = line("M5 2h9l5 5v15H5z M14 2v6h5 M8 12h8 M8 16h6");
const pdf = line(
  "M5 2h9l5 5v15H5z M14 2v6h5 M7 17c4-3 6-8 4-8-2 0 0 6 5 7 2 1-1 2-3 0-2-1-4-1-6 1z",
);
const code = line("m7.5 6-5 6 5 6 M16.5 6l5 6-5 6 M14 3l-4 18");
const terminal = line("M3 4h18v16H3z m4 5 3 3-3 3 m6 0h4");
const braces = line(
  "M9 3H7c-2 0-2 2-2 4v2c0 2-1 3-3 3 2 0 3 1 3 3v2c0 2 0 4 2 4h2 M15 3h2c2 0 2 2 2 4v2c0 2 1 3 3 3-2 0-3 1-3 3v2c0 2 0 4-2 4h-2",
);
const table = line("M3 4h18v16H3z M3 9h18 M3 14h18 M10 9v11");
const slide = line("M2 4h20 M4 4v12h16V4 M12 16v4m-4 2 4-2 4 2");
const database: IconNode = [
  ["ellipse", { cx: 12, cy: 5, rx: 8, ry: 3 }],
  ["path", { d: "M4 5v13c0 4 16 4 16 0V5 M4 11c0 4 16 4 16 0" }],
];
const lock = line("M5 10h14v11H5z M8 10V6a4 4 0 0 1 8 0v4 M12 14v3");
const link = line(
  "M8 12l-2 2a3 3 0 0 0 4 4l3-3 M11 9l3-3a3 3 0 0 1 4 4l-2 2 M9 15l6-6",
);
const font = line(
  "M3 19 9 4l6 15 M5.5 13h7 M16 12c5-2 5 1 5 3v4 M21 15c-6-1-7 5-2 4",
);

type Appearance = { label: TranslationKey; icon: IconNode; tone: Tone };
const kind = (label: TranslationKey, icon: IconNode, tone: Tone): Appearance => ({
  label,
  icon,
  tone,
});
const folderType = kind("fileTypes.folder", Folder, "folder");
const fallback = kind("fileTypes.file", File, "neutral");
const config = kind("fileTypes.config", Settings, "neutral");
const shell = kind("fileTypes.shell", terminal, "green");
const json = kind("fileTypes.json", braces, "purple");
const doc = kind("fileTypes.doc", textFile, "blue");
const md = kind("fileTypes.markdown", markdown, "blue");
const key = kind("fileTypes.key", lock, "folder");
const groups: [Appearance, string][] = [
  [md, "md markdown mdown mkd mdx"],
  [
    kind("fileTypes.video", video, "purple"),
    "mp4 m4v mov mkv webm avi wmv flv mpg mpeg m2ts",
  ],
  [kind("fileTypes.audio", sound, "teal"), "mp3 wav m4a flac aac ogg opus aiff wma"],
  [
    kind("fileTypes.image", picture, "green"),
    "png jpeg jpg gif webp svg bmp avif ico heic tif tiff raw",
  ],
  [
    kind("fileTypes.archive", archive, "folder"),
    "zip tar gz gzip tgz bz2 tbz2 xz txz zst rar 7z jar",
  ],
  [kind("fileTypes.pdf", pdf, "red"), "pdf"],
  [doc, "doc docx odt rtf epub"],
  [kind("fileTypes.text", textFile, "neutral"), "txt log rst"],
  [kind("fileTypes.spreadsheet", table, "green"), "csv tsv xls xlsx ods parquet"],
  [kind("fileTypes.slides", slide, "red"), "ppt pptx odp keynote"],
  [json, "json jsonc json5 jsonl ndjson"],
  [config, "toml yaml yml ini conf cfg properties env"],
  [shell, "sh bash zsh fish ksh bat cmd ps1 psm1"],
  [
    kind("fileTypes.code", code, "teal"),
    "rs go py r rb pl js jsx ts tsx mjs cjs mts cts lua swift kt kts java c h cpp hpp cs scala php dart html htm css scss less vue svelte xml ipynb",
  ],
  [kind("fileTypes.database", database, "teal"), "sql db sqlite sqlite3 db3 mdb"],
  [kind("fileTypes.font", font, "purple"), "ttf otf woff woff2"],
  [kind("fileTypes.lock", lock, "neutral"), "lock"],
  [key, "pem key pub crt cer p12 pfx"],
];
const extensions = new Map(
  groups.flatMap(([appearance, names]) =>
    names.split(" ").map((name): [string, Appearance] => [name, appearance]),
  ),
);
const knownNames = new Map<string, Appearance>([
  [".bashrc", shell],
  [".zshrc", shell],
  [".bash_profile", shell],
  [".zprofile", shell],
  [".profile", shell],
  [".bash_history", shell],
  [".zsh_history", shell],
  [".gitconfig", config],
  [".gitignore", config],
  [".gitattributes", config],
  [".editorconfig", config],
  [".npmrc", config],
  [".vimrc", config],
  ["authorized_keys", key],
  ["known_hosts", key],
  ["id_ed25519", key],
  ["id_rsa", key],
  ["dockerfile", shell],
  ["makefile", shell],
  ["readme", doc],
  ["license", doc],
]);

export const linkIcon = link;
export function fileAppearance(name: string, isFile: boolean): Appearance {
  if (!isFile) return folderType;
  const lower = name.toLowerCase();
  if (lower === ".env" || lower.startsWith(".env.")) return config;
  const exact = knownNames.get(lower);
  if (exact) return exact;
  const dot = lower.lastIndexOf(".");
  return dot > 0
    ? (extensions.get(lower.slice(dot + 1)) ?? fallback)
    : fallback;
}
