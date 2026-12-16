-- Feed inventories have a bounded stock. Only the inserters remove products.
local units, rows = {}, {}
local science = "agricultural-science-pack"

local function cell(surface, flux, egg, fuel, stop, drain)
  local i = #units
  local x, y = (i % 8) * 14 - 48.5, math.floor(i / 8) * 12 - 30.5
  local function put(name, dx, dy, direction)
    return assert(surface.create_entity{
      name = name, position = {x + dx, y + dy}, direction = direction, force = "player",
    })
  end
  local m = put("biochamber", 0, 0)
  m.set_recipe(science)
  assert(m.get_recipe().name == science)
  local function arm(dy, item)
    local e = put("fast-inserter", 2, dy, defines.direction.west)
    e.use_filters = true
    e.set_filter(1, item)
    e.inserter_stack_size_override = 1
    return e
  end
  local row = {
    flux = flux, egg = egg, fuel = fuel, stop = stop, drain = drain,
    counts = {0, 0, 0}, freshness_sum = {0, 0, 0},
  }
  units[i+1] = {
    machine = m, inputs = m.get_inventory(defines.inventory.crafter_input),
    burner = m.get_fuel_inventory(), output = arm(0, science),
    sink = put("steel-chest", 3, 0).get_inventory(defines.inventory.chest),
    discard = drain and arm(1, "spoilage"), trash = put("steel-chest", 3, 1), row = row,
  }
  rows[i+1] = row
end

local function setup()
  game.forces.player.research_all_technologies()
  local surface = game.planets.gleba.create_surface()
  surface.no_enemies_mode = true
  surface.request_to_generate_chunks({0, 0}, 3)
  surface.force_generate_chunk_requests()
  for _, e in pairs(surface.find_entities({{-60, -40}, {60, 40}})) do
    if e.valid and e.type ~= "character" then e.destroy() end
  end
  local tiles = {}
  for x = -56, 56 do
    for y = -36, 36 do tiles[#tiles+1] = {name = "concrete", position = {x, y}} end
  end
  surface.set_tiles(tiles, true, true, true)
  for _, flux in ipairs{0, 0.5} do
    for _, egg in ipairs{0, 0.5} do
      for _, fuel in ipairs{0, 0.5} do
        for _, stop in ipairs{"none", "supply", "output"} do
          for _, drain in ipairs{true, false} do cell(surface, flux, egg, fuel, stop, drain) end
        end
      end
    end
  end
end

local function supply(inv, item, age, limit)
  if inv.get_item_count(item) < limit then
    inv.insert{name = item, count = 1, spoil_percent = age}
  end
end

script.on_event(defines.events.on_tick, function(event)
  local tick = event.tick
  if tick == 1 then setup() end
  local phase = tick <= 3600 and 1 or tick <= 25200 and 2 or 3
  for _, unit in ipairs(units) do
    local r = unit.row
    unit.output.energy = phase == 2 and r.stop == "output" and 0 or 1e8
    if unit.discard then unit.discard.energy = 1e8 end
    if tick % 30 == 1 and (phase ~= 2 or r.stop ~= "supply") then
      supply(unit.inputs, "bioflux", r.flux, 2)
      supply(unit.inputs, "pentapod-egg", r.egg, 2)
      supply(unit.burner, "nutrients", r.fuel, 4)
    end
    local stack = unit.sink[1]
    if stack.valid_for_read then
      assert(stack.name == science)
      r.counts[phase] = r.counts[phase] + stack.count
      r.freshness_sum[phase] = r.freshness_sum[phase] + stack.count * (1 - stack.spoil_percent)
      if phase == 3 and not r.first_tick then r.first_tick = tick - 25200 end
      unit.sink.clear()
    end
    if tick == 25200 then r.before_restart = unit.machine.products_finished end
    if tick == 28800 then
      r.crafts_after = unit.machine.products_finished - r.before_restart
      r.cleared = unit.trash.get_item_count("spoilage")
      r.remaining = unit.machine.get_item_count("spoilage")
    end
  end
  if tick == 28800 then helpers.write_file("results.json", helpers.table_to_json(rows), false) end
end)
