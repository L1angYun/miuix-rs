// SPDX-License-Identifier: GPL-3.0-only
// Run with node --test tools/test-import-symbols.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const tool = fileURLToPath(new URL("./import-symbols.mjs", import.meta.url));
// One contour, one on-curve point at the origin, zero weight deltas.
const glyph = [
    "val MiuixIcons.Symbol.Wifi: VariableSymbol",
    "    get() = _wifi ?: VariableSymbol(",
    '        name = "Wifi",',
    "        category = SymbolCategory.Content,",
    '        encodedData = "o%Y9!!!!!!!!",',
    "        advanceWidth = 1400,",
    "        advanceWidthDeltaMin = -2,",
    "        defaultColor = Color(0xFFFA382E),",
    "    ).also { _wifi = it }",
    "",
].join("\r\n");

function fixture(t) {
    const root = mkdtempSync(join(tmpdir(), "miuix-symbols-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const input = join(root, "miuix-icons-symbol/src/commonMain/kotlin/top/yukonga/miuix/kmp/icon/symbol");
    const output = join(root, "src/symbols");
    mkdirSync(input, { recursive: true });
    mkdirSync(output, { recursive: true });
    const binary = join(output, "outlines.bin");
    const table = join(output, "outlines.rs");
    writeFileSync(binary, "old bytes");
    const run = () => spawnSync(process.execPath, [tool, root], {
        cwd: root, encoding: "utf8", windowsHide: true,
    });
    return { input, output, binary, table, run };
}

test("conversion preserves distinct canonical names with identical outlines", (t) => {
    const { input, binary, table, run } = fixture(t);
    writeFileSync(join(input, "Wifi.kt"), glyph);
    writeFileSync(join(input, "Alarm.kt"), glyph.replaceAll("Wifi", "Alarm").replaceAll("_wifi", "_alarm"));
    const result = run();
    assert.equal(result.status, 0, result.stderr);
    assert.match(readFileSync(table, "utf8"), /\(Alarm, 0, "Content", 0xFFFA382E\),\n    \(Wifi, 23, "Content", 0xFFFA382E\),/);
    const bytes = readFileSync(binary);
    assert.equal(bytes.length, 46);
    assert.deepEqual([0, 2, 4].map(i => bytes.readInt16LE(i)), [1400, -2, 0]);
});

test("empty, stale, duplicate and unsupported sources cannot replace either output", (t) => {
    const { input, output, binary, table, run } = fixture(t);
    writeFileSync(table, "old table");
    for (const text of [
        null, glyph.replace('"Wifi"', '"WiFi"'), glyph.replace(".Wifi:", ".WiFi:"),
        glyph + glyph, glyph.replace("1400,", "1400,\n        advanceWidth = 1400,"),
        glyph.replace("1400,", "1400.5,"), glyph.replace("advanceWidth =", "ascent ="),
        glyph.replace("Color(0xFFFA382E)", "Color.Red"),
        glyph.replace("o%Y9!!!!!!!!", "o%>.E~~%+!!!!!!!!"), // point count 2^32 + 1
    ]) {
        if (text) writeFileSync(join(input, "Wifi.kt"), text);
        assert.notEqual(run().status, 0);
        assert.equal(readFileSync(binary, "utf8"), "old bytes");
        assert.equal(readFileSync(table, "utf8"), "old table");
        assert.deepEqual(readdirSync(output).sort(), ["outlines.bin", "outlines.rs"]);
    }
});

test("failed table rename restores the old binary", (t) => {
    const { input, output, binary, table, run } = fixture(t);
    writeFileSync(join(input, "Wifi.kt"), glyph);
    mkdirSync(table); // A file cannot replace a directory on Windows or Unix.
    const result = run();
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /rename/);
    assert.equal(readFileSync(binary, "utf8"), "old bytes");
    assert.deepEqual(readdirSync(output).sort(), ["outlines.bin", "outlines.rs"]);
});
