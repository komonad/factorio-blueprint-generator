local function watch_pickups(c)
  local targets={}
  for _,m in ipairs(c.machines) do
    if not m.automatic and next(m.quantities) then targets[m.e.unit_number]=m end
  end
  c.pickups={}
  for i,arm in ipairs(c.arms) do
    local a,b=arm.pickup_target,arm.drop_target
    local target=b and targets[b.unit_number]
    if target and a and a.type=="transport-belt" and not arm.use_filters then
      c.pickups[#c.pickups+1]={arm=arm,row=c.hands[i].row,m=target,
        l=a.get_transport_line(1),r=a.get_transport_line(2),occupied=0,moved=0}
    end
  end
end

-- The hand is observed every tick. Belt inventory and machine status are
-- sampled together at the end of each second the hand has stayed empty.
local function sample_pickups(c,second)
  for _,p in ipairs(c.pickups) do
    local row,m=p.row,p.m
    if p.occupied==row.occupied_ticks and p.moved==row.moved and
       p.arm.status==defines.entity_status.waiting_for_source_items and
       m.e.status==defines.entity_status.item_ingredient_shortage then
      for item,need in pairs(m.quantities) do
        if m.input.get_item_count(item)<need then
          local count=p.l.get_item_count(item)+p.r.get_item_count(item)
          if count>0 then
            row.pickup_wait=row.pickup_wait or {}
            local w=row.pickup_wait[item] or {first_s=second,samples=0,peak_items=0}
            w.samples=w.samples+1
            w.last_s=second
            w.peak_items=math.max(w.peak_items,count)
            row.pickup_wait[item]=w
          end
        end
      end
    end
    p.occupied,p.moved=row.occupied_ticks,row.moved
  end
end
