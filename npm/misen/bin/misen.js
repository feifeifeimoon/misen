#!/usr/bin/env node
"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const pkg = require("../package.json");
const VERSION = pkg.version;
const REPO = "feifeifeimoon/misen";
const BASE_URL =
  process.env.MISEN_DOWNLOAD_BASE_URL ||
  `https://github.com/${REPO}/releases/download/v${VERSION}`;

function resolveTarget() {
  const key = `${process.platform}-${process.arch}`;
  const map = {
    "win32-x64": {
      archive: `misen-v${VERSION}-windows-x64.zip`,
      exe: "misen.exe",
    },
    "darwin-arm64": {
      archive: `misen-v${VERSION}-darwin-arm64.tar.gz`,
      exe: "misen",
    },
    "darwin-x64": {
      archive: `misen-v${VERSION}-darwin-x64.tar.gz`,
      exe: "misen",
    },
    "linux-x64": {
      archive: `misen-v${VERSION}-linux-x64.tar.gz`,
      exe: "misen",
    },
    "linux-arm64": {
      archive: `misen-v${VERSION}-linux-arm64.tar.gz`,
      exe: "misen",
    },
  };
  const target = map[key];
  if (!target) {
    throw new Error(
      `Unsupported platform/arch '${key}'. Prebuilt binaries are published for: ${Object.keys(
        map
      ).join(", ")}. You can also build from source with 'cargo install --git https://github.com/${REPO}'.`
    );
  }
  return target;
}

function getCacheDir() {
  if (process.env.MISEN_CACHE_DIR) {
    return path.join(process.env.MISEN_CACHE_DIR, `v${VERSION}`);
  }
  if (process.platform === "win32") {
    const local = process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local");
    return path.join(local, "misen", "bin", `v${VERSION}`);
  }
  const xdg = process.env.XDG_CACHE_HOME || path.join(os.homedir(), ".cache");
  return path.join(xdg, "misen", `v${VERSION}`);
}

async function fetchBuffer(url) {
  const res = await fetch(url, {
    redirect: "follow",
    headers: { "User-Agent": `misen-npm/${VERSION}` },
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} fetching ${url}`);
  }
  return Buffer.from(await res.arrayBuffer());
}

async function verifyChecksumIfAvailable(archiveName, data) {
  try {
    const sumsBuf = await fetchBuffer(`${BASE_URL}/SHA256SUMS.txt`);
    const lines = sumsBuf.toString("utf8").split(/\r?\n/);
    const expectedLine = lines.find((l) => l.trim().endsWith(` ${archiveName}`) || l.trim().endsWith(`*${archiveName}`));
    if (!expectedLine) return;
    const expected = expectedLine.trim().split(/\s+/)[0].toLowerCase();
    const actual = crypto.createHash("sha256").update(data).digest("hex").toLowerCase();
    if (actual !== expected) {
      throw new Error(
        `SHA-256 mismatch for ${archiveName}: expected ${expected}, got ${actual}`
      );
    }
  } catch (err) {
    if (String(err.message).includes("SHA-256 mismatch")) {
      throw err;
    }
    // If SHA256SUMS.txt is temporarily unavailable, proceed gracefully.
  }
}

function extractArchive(archivePath, destDir) {
  const isZip = archivePath.endsWith(".zip");
  const args = isZip
    ? ["-xf", archivePath, "-C", destDir]
    : ["-xzf", archivePath, "-C", destDir];
  // On Windows, prefer System32's bsdtar (handles .zip natively even when Git/MSYS2 GNU tar is earlier in PATH)
  let tarBin = "tar";
  if (process.platform === "win32" && isZip) {
    const sysTar = path.join(process.env.SystemRoot || "C:\\Windows", "System32", "tar.exe");
    if (fs.existsSync(sysTar)) {
      tarBin = sysTar;
    }
  }
  const res = spawnSync(tarBin, args, { stdio: "pipe" });
  if (res.error || res.status !== 0) {
    const detail = (res.error?.message || res.stderr || res.stdout || "").toString("utf8").trim();
    throw new Error(`Failed to extract ${path.basename(archivePath)} via ${tarBin}: ${detail}`);
  }
}

async function ensureBinary() {
  if (process.env.MISEN_BIN) {
    if (!fs.existsSync(process.env.MISEN_BIN)) {
      throw new Error(`MISEN_BIN points to missing file: ${process.env.MISEN_BIN}`);
    }
    return process.env.MISEN_BIN;
  }

  const { archive, exe } = resolveTarget();
  const cacheDir = getCacheDir();
  const binPath = path.join(cacheDir, exe);
  if (fs.existsSync(binPath)) {
    return binPath;
  }

  fs.mkdirSync(cacheDir, { recursive: true });
  const url = `${BASE_URL}/${archive}`;
  process.stderr.write(`[misen] Downloading v${VERSION} (${archive})...\n`);
  const data = await fetchBuffer(url);
  await verifyChecksumIfAvailable(archive, data);

  const tmpDir = fs.mkdtempSync(path.join(cacheDir, ".tmp-"));
  const archivePath = path.join(tmpDir, archive);
  try {
    fs.writeFileSync(archivePath, data);
    extractArchive(archivePath, tmpDir);

    const extractedBin = path.join(tmpDir, exe);
    if (!fs.existsSync(extractedBin)) {
      throw new Error(`Archive ${archive} did not contain expected binary '${exe}'`);
    }
    if (process.platform !== "win32") {
      fs.chmodSync(extractedBin, 0o755);
    }
    // Atomic rename into final cache location (tolerates concurrent npx runs)
    try {
      fs.renameSync(extractedBin, binPath);
    } catch (e) {
      if (!fs.existsSync(binPath)) throw e;
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }

  return binPath;
}

async function main() {
  let binPath;
  try {
    binPath = await ensureBinary();
  } catch (err) {
    process.stderr.write(`[misen] Error: ${err.message}\n`);
    process.exit(1);
  }

  const child = spawnSync(binPath, process.argv.slice(2), {
    stdio: "inherit",
    windowsHide: false,
  });

  if (child.error) {
    process.stderr.write(`[misen] Failed to execute ${binPath}: ${child.error.message}\n`);
    process.exit(1);
  }
  if (child.signal) {
    process.kill(process.pid, child.signal);
  }
  process.exit(child.status ?? 1);
}

main();
