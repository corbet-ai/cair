// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createEmbedder } from "../src/index.js";
import { resolveStaticFile } from "./harness.js";

function mockTransformers({ onLoad, onNet } = {}) {
  return {
    env: {},
    AutoTokenizer: {
      from_pretrained: async () => (texts, opts) => ({ texts, opts }),
    },
    AutoConfig: {
      from_pretrained: async () => ({ vision_config: {}, audio_config: {} }),
    },
    EmbeddingGemma2Model: {
      from_pretrained: async (_model, opts) => {
        onLoad?.(opts);
        return async (inputs) => {
          onNet?.(inputs);
          const n = inputs.texts.length;
          const data = new Float32Array(n * 768).fill(1);
          return { sentence_embedding: { dims: [n, 768], data } };
        };
      },
    },
  };
}

test("wasm default dtype is fp16", async () => {
  const seen = {};
  for (const [device, want] of [["wasm", "fp16"], ["webgpu", "q4f16"], ["cpu", "q4"]]) {
    const e = await createEmbedder({
      device,
      transformers: mockTransformers({ onLoad: (opts) => { seen[device] = opts.dtype; } }),
    });
    assert.equal(seen[device], want);
    assert.equal(e.backend, `transformers.js-${want}`);
    await e.dispose();
  }
});

test("resolveStaticFile blocks sibling-prefix traversal and symlinks", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "cmbd-web-test-"));
  try {
    const models = path.join(tmp, "models");
    const secret = path.join(tmp, "models-secret");
    fs.mkdirSync(models);
    fs.mkdirSync(secret);
    const ok = path.join(models, "ok.txt");
    const key = path.join(secret, "key.txt");
    const link = path.join(models, "link.txt");
    fs.writeFileSync(ok, "ok");
    fs.writeFileSync(key, "secret");
    fs.symlinkSync(key, link);

    assert.equal(resolveStaticFile(models, "/ok.txt"), fs.realpathSync(ok));
    assert.equal(resolveStaticFile(models, "/../models-secret/key.txt"), null);
    assert.equal(resolveStaticFile(models, "/link.txt"), null);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("embed refuses out-of-range maxTokens", async () => {
  let calls = 0;
  const e = await createEmbedder({
    device: "cpu",
    transformers: mockTransformers({ onNet: () => { calls++; } }),
  });
  await assert.rejects(() => e.embed(["hi"], { maxTokens: 16384 }), /unsupported/);
  await assert.rejects(() => e.embed(["hi"], { maxTokens: 0 }), /unsupported/);
  assert.equal(calls, 0);
  await e.dispose();
});

test("embed refuses non-positive batchSize", async () => {
  let calls = 0;
  const e = await createEmbedder({
    device: "cpu",
    transformers: mockTransformers({
      onNet: () => {
        calls++;
        if (calls > 2) throw new Error("infinite loop");
      },
    }),
  });
  await assert.rejects(() => e.embed(["hello"], { batchSize: 0 }), /unsupported/);
  await assert.rejects(() => e.embed(["hello"], { batchSize: -1 }), /unsupported/);
  assert.equal(calls, 0);
  await e.dispose();
});

test("embed refuses unknown format before inference", async () => {
  let calls = 0;
  const e = await createEmbedder({
    device: "cpu",
    transformers: mockTransformers({ onNet: () => { calls++; } }),
  });
  await assert.rejects(() => e.embed(["hi"], { format: "i8" }), /unsupported/);
  assert.equal(calls, 0);
  await e.dispose();
});
