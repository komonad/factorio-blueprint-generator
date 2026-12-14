-- Append to simulation.lua in a separate lab. Sample after the production meters,
-- using the same commissioned entities and the same on_tick boundary.
local measure_tick = assert(script.get_event_handler(defines.events.on_tick))
local probes, samples = {}, {}

local function lane(belt)
  assert(belt.direction == defines.direction.east and belt.type == "transport-belt")
  return {other=belt.get_transport_line(1), line=belt.get_transport_line(2)}
end

local function attach(c, focus)
  local x,y = focus.x+c.dx, focus.y+c.dy
  local arm = assert(placed(c.surface, "stack-inserter", {x,y}))
  local source = assert(arm.pickup_target)
  assert(source.get_recipe().name == focus.item)
  local sink
  for _,out in ipairs(c.sinks) do
    if out.name == focus.item then sink = out.belt end
  end
  local function belt(bx)
    return lane(assert(placed(c.surface, "turbo-transport-belt", {bx,y+1})))
  end
  return {arm=arm, item=focus.item, source=source.get_output_inventory(),
          upstream=belt(focus.upstream+c.dx), landing=belt(x), next=belt(x+1),
          outlet=lane(assert(sink))}
end

-- The upstream tile can see a through stack and a hand deposit on the same tick.
-- Prime the seen set before counting entries. IDs follow a stack around corners.
local function entry(ref, item, shared)
  assert(ref.other.get_item_count() == 0, "expected a single occupied lane")
  local now, first, second = {}, 0, 0
  for _,v in ipairs(ref.line.get_detailed_contents()) do
    assert(v.stack.name == item and v.stack.count == 4, "expected full target stacks")
    if ref.last and not ref.last[v.unique_id] then
      assert(v.unique_id > 0 and (first == 0 or shared and second == 0), "ambiguous stack entry")
      if first == 0 then first = v.unique_id else second = v.unique_id end
    end
    now[v.unique_id] = true
  end
  ref.last = now
  if shared then return first, second end
  return first
end

local function snapshot(p)
  local arm = p.arm
  local held, tip = arm.held_stack, arm.held_stack_position
  assert(not held.valid_for_read or held.name == p.item)
  assert(p.landing.other.get_item_count() == 0)
  return {
    held.valid_for_read and held.count or 0, statuses[arm.status],
    math.floor((tip.x-arm.position.x)*256+0.5), math.floor((tip.y-arm.position.y)*256+0.5),
    p.source.get_item_count(p.item), p.landing.line.get_item_count(),
    p.landing.line.can_insert_at(0.5) and 1 or 0,
    entry(p.next,p.item), entry(p.outlet,p.item), entry(p.upstream,p.item,true)
  }
end

script.on_event(defines.events.on_tick, function(event)
  measure_tick(event)
  local tick = event.tick - cfg.warmup*60
  if tick < -cfg.lookback or tick > cfg.seconds*60 then return end
  if #probes == 0 then
    for _,p in ipairs(cfg.focus) do probes[#probes+1] = attach(contexts[1],p) end
  end
  local row = {tick}
  for _,p in ipairs(probes) do row[#row+1] = snapshot(p) end
  samples[#samples+1] = row
  if tick == cfg.seconds*60 then
    local data = {id=contexts[1].spec.id, samples=samples}
    helpers.write_file("discharge.json", helpers.table_to_json(data), false)
  end
end)
