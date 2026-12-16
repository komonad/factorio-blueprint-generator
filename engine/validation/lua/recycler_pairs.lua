-- Run on an empty laboratory surface. All cells share the same simulation.
local cells, rows = {}, {}
local function cell(surface, item, hand, buffered, copy)
  local x, y = (#cells % 12) * 14 - 80, math.floor(#cells / 12) * 11 - 62
  local function put(name, dx, dy, direction)
    return assert(surface.create_entity{
      name = name, position = {x + dx, y + dy}, force = "player",
      quality = "legendary", direction = direction or defines.direction.north,
    })
  end
  local a = put("recycler", 2, 3, defines.direction.east)
  local b = put("recycler", buffered and 3 or 6, buffered and 5 or 3, defines.direction.west)
  local source = put("steel-chest", 0.5, 0.5)
  local hand_in = put("bulk-inserter", 0.5, 1.5)
  hand_in.inserter_stack_size_override = hand
  for _, m in ipairs{a,b} do
    assert(m.get_module_inventory().insert{name = "speed-module-3", quality = "legendary", count = 4} == 4)
  end
  local machines, bins = {a, b, hand_in}, {}
  if buffered then
    bins = {put("steel-chest", 4.5, 2.5), put("steel-chest", 0.5, 5.5)}
    machines[4] = put("bulk-inserter", 4.5, 3.5)
    machines[5] = put("bulk-inserter", 0.5, 4.5, defines.direction.south)
    local wire = defines.wire_connector_id.circuit_red
    for _, bin in ipairs(bins) do
      assert(bin.get_wire_connector(wire, true).connect_to(hand_in.get_wire_connector(wire, true)))
    end
    local control = hand_in.get_or_create_control_behavior()
    control.circuit_enable_disable = true
    control.circuit_condition = {
      first_signal = {type = "virtual", name = "signal-everything"}, comparator = "<", constant = 80,
    }
    assert(control.circuit_condition.constant == 80)
  end
  local row = {item = item, hand = hand, layout = buffered and "buffered" or "direct", copy = copy}
  rows[#rows+1] = row
  cells[#cells+1] = {machines = machines, bins = bins, row = row, source = source, added = 0}
end

script.on_event(defines.events.on_tick, function(event)
  local tick = event.tick
  if tick == 1 then
    game.forces.player.research_all_technologies()
    local surface = game.surfaces[1]
    surface.request_to_generate_chunks({0,0}, 4)
    surface.force_generate_chunk_requests()
    for _, entity in pairs(surface.find_entities({{-99,-90},{99,100}})) do
      if entity.valid and entity.type ~= "character" then entity.destroy() end
    end
    for _, item in ipairs{"solid-fuel", "iron-gear-wheel", "electronic-circuit", "low-density-structure"} do
      for _, hand in ipairs{1, 4, 12} do
        for copy = 1, 6 do
          cell(surface, item, hand, false, copy)
          cell(surface, item, hand, true, copy)
        end
      end
    end
  end
  for _, unit in ipairs(cells) do
    for _, m in ipairs(unit.machines) do m.energy = 1e8 end
    local row = unit.row
    if tick % 30 == 1 then
      unit.added = unit.added + unit.source.insert{name = row.item, count = 80}
    end
    if tick % 1800 == 0 and tick <= 7200 then
      local a, b = unit.machines[1], unit.machines[2]
      local key = tostring(tick / 60)
      row["withdrawn_"..key] = unit.added - unit.source.get_item_count(row.item)
      row["a_"..key] = a.products_finished
      row["b_"..key] = b.products_finished
      row["a_out_"..key] = a.get_output_inventory().get_item_count()
      row["b_out_"..key] = b.get_output_inventory().get_item_count()
      row["bins_"..key] = 0
      for _, bin in ipairs(unit.bins) do
        row["bins_"..key] = row["bins_"..key] + bin.get_item_count()
      end
    end
  end
  if tick == 7200 then helpers.write_file("results.json", helpers.table_to_json(rows), false) end
end)
