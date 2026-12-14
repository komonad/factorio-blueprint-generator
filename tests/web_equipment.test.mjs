import assert from "node:assert/strict";
import { test } from "node:test";
import {
  equipmentError,
  equipmentSummary,
  readDomain,
  readModule,
  writeDomain,
  writeModule,
} from "../web/equipment.js";

const settings = {
  grades: ["normal", "uncommon", "rare", "epic", "legendary"],
  quality: {
    machines: "legendary",
    beacons: "legendary",
    modules: "legendary",
    inserters: "legendary",
  },
  modules: {
    productivity: { tier: 3, quality: "legendary" },
    speed: { tier: 3, quality: "legendary" },
    beacon: { tier: 3, quality: "legendary" },
  },
  poles: { substation: { normal: {} } },
  power: { pole: "substation", quality: "normal", alignment: "adaptive" },
};
const row = {
  recipe: "electronic-circuit",
  machines: [
    { machine: "electromagnetic-plant", max_prod: 5 },
    { machine: "assembling-machine-3", max_prod: 4 },
  ],
  chosen: { machine: "electromagnetic-plant", prod: 4 },
};

test("an explicit domain preserves zero and multiple choices without changing other recipes", () => {
  const config = {
    buildings: { "electronic-circuit": "assembling-machine-3", "copper-cable": "foundry" },
    productivity_modules: { "electronic-circuit": 0 },
  };
  assert.deepEqual(readDomain(config, row), { "assembling-machine-3": [0] });
  const choices = { "electromagnetic-plant": [0, 5], "assembling-machine-3": [0, 2] };
  writeDomain(config, row.recipe, choices);
  assert.deepEqual(readDomain(config, row), choices);
  assert.deepEqual(config.buildings, { "copper-cable": "foundry" });
  assert.equal(config.productivity_modules, undefined);
  writeDomain(config, row.recipe);
  assert.deepEqual(config, { buildings: { "copper-cable": "foundry" } });
  assert.deepEqual(readDomain(config, row), { "electromagnetic-plant": [4] });
});

test("a machine list exposes each legal productivity count including an empty set of modules", () => {
  assert.deepEqual(readDomain({ equipment: { [row.recipe]: ["assembling-machine-3"] } }, row), {
    "assembling-machine-3": [0, 1, 2, 3, 4],
  });
});

test("quality and pole options follow the active catalog", () => {
  const config = { quality: { inserters: "normal" } };
  assert.equal(equipmentError(config, settings), undefined);
  assert.match(
    equipmentSummary(config, settings, (x) => x),
    /分项品质/,
  );
  assert.match(equipmentError({ quality: { beacons: "invalid" } }, settings), /品质/);
  assert.match(equipmentError({ power: { quality: "rare" } }, settings), /供电/);
  assert.match(equipmentError({ equipment: [] }, settings), /JSON/);
});

test("module defaults apply per field and respect a shared quality", () => {
  const config = {
    quality: { modules: "uncommon" },
    modules: { productivity: { tier: 2 }, speed: { quality: "normal" } },
  };
  const original = structuredClone(config);
  assert.equal(equipmentError(config, settings), undefined);
  assert.deepEqual(readModule(config, settings, "productivity"), { tier: 2, quality: "uncommon" });
  assert.deepEqual(readModule(config, settings, "speed"), { tier: 3, quality: "normal" });
  assert.deepEqual(readModule(config, settings, "beacon"), { tier: 3, quality: "uncommon" });
  assert.deepEqual(config, original);
  writeModule(config, settings, "speed", "tier", 1);
  writeModule(config, settings, "beacon", "quality", "legendary");
  assert.deepEqual(config.modules, {
    productivity: { tier: 2 },
    speed: { tier: 1, quality: "normal" },
    beacon: { quality: "legendary" },
  });
  writeModule(config, settings, "speed", "tier", 3);
  writeModule(config, settings, "beacon", "quality", "uncommon");
  assert.deepEqual(config, original);
});

test("editing a module leaves unrelated explicit defaults intact", () => {
  const config = { modules: { productivity: { tier: 3, quality: "legendary" } } };
  writeModule(config, settings, "productivity", "quality", "epic");
  assert.deepEqual(config.modules.productivity, { tier: 3, quality: "epic" });
  writeModule(config, settings, "productivity", "tier", 1);
  writeModule(config, settings, "productivity", "quality", "legendary");
  assert.deepEqual(config, { modules: { productivity: { tier: 1 } } });
  writeModule(config, settings, "productivity", "tier", 3);
  assert.deepEqual(config, {});
});

test("equipment summary uses effective module grades, excluding a fully shadowed default", () => {
  const config = { quality: { modules: "normal" }, modules: settings.modules };
  assert.match(
    equipmentSummary(config, settings, (x) => x),
    /legendary设备/,
  );
  assert.match(
    equipmentSummary({ modules: { speed: { quality: "rare" } } }, settings, (x) => x),
    /分项品质/,
  );
});

test("module roles, tier ranges and qualities are checked at import", () => {
  for (const modules of [
    null,
    [],
    { beacon: null },
    { speed: [] },
    { tower: {} },
    { speed: { level: 2 } },
  ])
    assert.match(equipmentError({ modules }, settings), /modules/);
  for (const tier of [-1, 0, 1.5, 4, "2", true, null])
    assert.match(equipmentError({ modules: { productivity: { tier } } }, settings), /等级/);
  for (const quality of ["rarely", null, 1])
    assert.match(equipmentError({ modules: { speed: { quality } } }, settings), /品质/);
});
