-- The drop belt or the only arm leaving a return chest measures ejected
-- items. Include both inventories to count production at the crafting tick.
local function bind_recovery(c)
  if not c.spec.recovery then return end
  local function at(name,p)
    return assert(placed(c.surface,name,{p[1]+c.dx,p[2]+c.dy}),name)
  end
  local refs={}
  for _,ref in ipairs(c.machines) do refs[ref.e.unit_number]=ref end
  for _,entry in ipairs(c.spec.recovery.machines) do
    local e=at("recycler",entry.center)
    local r={fixed=entry.recipe,machine=e,out=e.get_output_inventory(),produced={},returned={}}
    if r.fixed then
      local belt=at(entry.belt,entry.drop)
      r.lines={belt.get_transport_line(1),belt.get_transport_line(2)}
    else
      r.bin=at("steel-chest",entry.drop).get_inventory(defines.inventory.chest)
      r.stack=at(entry.inserter,entry.pickup).held_stack
    end
    refs[e.unit_number].recovery=r
  end
end

local function recovery_lines(r)
  local now={}
  for _,line in ipairs(r.lines) do
    for _,e in ipairs(line.get_detailed_contents()) do
      local k,n=e.stack.name,e.stack.count
      now[e.unique_id]=n
      if r.prev then
        local q=n-(r.prev[e.unique_id] or 0)
        if q>0 then r.produced[k]=(r.produced[k] or 0)+q end
      end
    end
  end
  r.prev=now
end

local function recovery_snapshot(r,start)
  local function inventory(inv)
    for _,s in pairs(inv.get_contents()) do
      r.produced[s.name]=(r.produced[s.name] or 0)+(start and -s.count or s.count)
    end
  end
  inventory(r.out)
  if r.bin then
    inventory(r.bin)
    if start then
      r.held=r.stack.valid_for_read and r.stack.count or 0
      r.initial=r.bin.get_item_count()+r.out.get_item_count()
      r.last=r.initial
      r.taken=0
      local recipe=r.machine.get_recipe()
      r.pending=r.machine.is_crafting() and recipe and recipe.name
    end
  elseif start then recovery_lines(r) end
  if start then return end
  return {produced=r.produced,returned=r.returned,
    opening=r.initial,closing=r.bin and r.bin.get_item_count()+r.out.get_item_count()}
end

local function recovery_tick(c,ref,active,count)
  local r=ref.recovery
  if r.fixed then
    if active and active~=r.fixed then fail(c,"unexpected recipe "..detail(c,ref.e)) end
    recovery_lines(r)
    return active
  end
  -- A furnace can select the next ingredient on its completion tick. Only
  -- an unfinished craft at the previous tick owns that completion.
  local completed=r.pending or active
  r.pending=ref.e.is_crafting() and active
  local held=r.stack.valid_for_read and r.stack.count or 0
  if held>r.held then
    local k=r.stack.name
    r.produced[k]=(r.produced[k] or 0)+held-r.held
    r.taken=r.taken+held-r.held
  end
  r.held=held
  if count>0 then
    local now=r.bin.get_item_count()+r.out.get_item_count()+r.taken
    -- Self-recycling survivors are omitted on both sides of the native
    -- production statistics. Only gains during that recipe are survivors.
    local k=c.spec.recovery.returns[completed]
    if k and now>r.last then r.returned[k]=(r.returned[k] or 0)+now-r.last end
    r.last=now
  end
  return completed
end
