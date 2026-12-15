-- A source can have several outgoing arms. Count increases in held stacks
-- at pickup, when the items leave the metered chest and output inventory.
local function bind_recovery_arms(r,entry,at)
  r.bin=at("steel-chest",entry.drop).get_inventory(defines.inventory.chest)
  r.arms={}
  for _,arm in ipairs(entry.arms) do
    r.arms[#r.arms+1]={stack=at(arm.inserter,arm.pickup).held_stack}
  end
end

local function sample_recovery_arms(r,start)
  if start then r.counts={} end
  for i,arm in ipairs(r.arms) do
    local stack=arm.stack
    local n=stack.valid_for_read and stack.count or 0
    if start then
      r.counts[i]=0
    elseif n>arm.last then
      local delta=n-arm.last
      local item=stack.name
      r.produced[item]=(r.produced[item] or 0)+delta
      r.counts[i]=r.counts[i]+delta
    end
    arm.last=n
  end
end
