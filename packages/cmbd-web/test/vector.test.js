// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Vector, readSet, writeSet, comparable, applyPrompt, titledDocument, payloadLen, f32ToF16Bits, f16BitsToF32 } from "../src/vector.js";

const fx = (p) => new Uint8Array(readFileSync(new URL(`../../../fixtures/${p}`, import.meta.url)));
const reference = () => readSet(fx("reference/embeddinggemma-2.fp32.cmbv"));

// The Rust crate wrote these files (crates/cmbd-conformance/tests/golden.rs);
// the JS arithmetic must reproduce them byte for byte.
for (const [name, dims, format] of [["ref.256.int8.cmbv", 256, "int8"], ["ref.128.f16.cmbv", 128, "f16"], ["ref.512.f32.cmbv", 512, "f32"]]) {
  test(`golden ${name} is byte-identical to the Rust output`, () => {
    const out = writeSet(reference().vectors.map((v) => v.truncate(dims).convert(format)));
    assert.deepEqual(out, fx(`golden/${name}`));
  });
  test(`golden ${name} reads back`, () => {
    const set = readSet(fx(`golden/${name}`));
    assert.equal(set.vectors.length, 50);
    assert.equal(set.provenance.dims, dims);
    assert.deepEqual(writeSet(set.vectors), fx(`golden/${name}`));
  });
}

test("f16 conversion round trips every half value", () => {
  for (let h = 0; h < 0x10000; h++) {
    const x = f16BitsToF32(h);
    if (Number.isNaN(x)) continue;
    assert.equal(f32ToF16Bits(Math.fround(x)), h);
  }
});

test("foreign vectors are refused by provenance, not width", () => {
  const r = reference().vectors[0].truncate(256);
  const other = Vector.fromF32({ model: "other/model", backend: "t", prompt: "none" }, new Float32Array(256).fill(0.0625));
  assert.throws(() => r.cosine(other), /different models/);
  const clustering = Vector.fromF32({ model: r.provenance.model, backend: "t", prompt: "clustering" }, r.toF32());
  assert.throws(() => r.cosine(clustering), /preprocessing/);
  const wide = reference().vectors[1];
  assert.ok(wide.cosine(r.convert("int8")) > -1);
  assert.throws(() => comparable({ ...r.provenance, dims: 300 }, r.provenance), /offers widths/);
});

test("prompts are the model card prefixes", () => {
  assert.equal(applyPrompt("none", "x"), "x");
  assert.equal(applyPrompt("search_query", "x"), "task: search result | query: x");
  assert.equal(applyPrompt("document", "x"), "title: none | text: x");
  assert.equal(titledDocument("T", "x"), "title: T | text: x");
  assert.throws(() => applyPrompt("nope", "x"));
});

test("unknown format is rejected", () => {
  const r = reference().vectors[0].truncate(256);
  assert.throws(() => r.convert("i8"), /unsupported/);
  assert.throws(() => r.convert("f64"), /unsupported/);
  assert.throws(() => payloadLen("i8", 256), /unsupported/);
  assert.throws(() => Vector.fromPayload({ ...r.provenance, format: "i8" }, new Uint8Array(4 + r.dims)), /unsupported/);
});

test("readSet rejects truncated header and zero-dim payload", () => {
  const enc = new TextEncoder();
  const baseProv = {
    model: "google/embeddinggemma-2",
    backend: "test",
    prompt: "none",
    truncation: 8192,
    dims: 1,
    format: "f32",
  };
  const h1 = enc.encode(JSON.stringify({ provenance: baseProv, count: 0 }));
  const trunc = new Uint8Array(12 + h1.length);
  trunc.set([0x43, 0x4d, 0x42, 0x56, 1], 0);
  new DataView(trunc.buffer).setUint32(8, h1.length + 100, true);
  trunc.set(h1, 12);
  assert.throws(() => readSet(trunc), /truncated header|format/);

  const h2 = enc.encode(JSON.stringify({ provenance: { ...baseProv, dims: 0 }, count: 1 }));
  const zero = new Uint8Array(12 + h2.length);
  zero.set([0x43, 0x4d, 0x42, 0x56, 1], 0);
  new DataView(zero.buffer).setUint32(8, h2.length, true);
  zero.set(h2, 12);
  assert.throws(() => readSet(zero), /format/);
});
