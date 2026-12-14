import assert from "node:assert/strict";
import { test } from "node:test";
import { equipmentError, equipmentSummary, readDomain, writeDomain } from "../web/equipment.js";

const settings = {
  grades: ["normal", "uncommon", "rare", "epic", "legendary"],
  quality: {
    machines: "legendary",
    beacons: "legendary",
    modules: "legendary",
    inserters: "legendary",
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
