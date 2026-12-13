-- Material exchange between isolated plots. The sender supplies real items and
-- the receiving loader has no infinity filters from the first simulation tick.
local M={}
local origins,receivers,flights={},{},{}

local function terminal(groups,case,key,exporting)
  local tag=case.spec.id.."/"..key
  if groups[tag] then return groups[tag] end
  local t={ports={},stats=case.stats,item=key,index=1,withdrawn=0,stock=0,room=0,inserted=0}
  for _,e in pairs(case.surface.find_entities_filtered{name="ee-infinity-loader"}) do
    local match=false
    if exporting then
      for _,s in ipairs(case.sinks) do
        if s.name==key and s.e==e then match=true break end
      end
    elseif e.loader_type=="output" and e.get_filter(1).name==key then
      assert(e.get_filter(2).name==key,"mixed cargo input")
      match=true
    end
    if match then
      local chest=assert(case.surface.find_entity("ee-infinity-loader-chest",e.position))
      chest.infinity_container_filters={}
      chest.remove_unfiltered_items=false
      local inv=chest.get_inventory(defines.inventory.chest)
      inv.clear()
      t.ports[#t.ports+1]=inv
    end
  end
  assert(#t.ports>0,"missing cargo port "..tag)
  groups[tag]=t
  return t
end

function M.connect(contexts,contracts)
  local cases={}
  for _,c in ipairs(contexts) do cases[c.spec.id]=c end
  for _,r in ipairs(contracts) do
    local a=terminal(origins,cases[r.origin],r.item,true)
    local b=terminal(receivers,cases[r.destination],r.item,false)
    a.room=a.room+r.batch*2
    b.room=b.room+r.batch*2
    -- Reserve room for the normal pipeline and one load waiting to unload.
    local limit=1+math.ceil(r.delay/r.period)
    local info={flight_limit=limit,item=r.item,origin=r.origin,destination=r.destination,batch=r.batch,
                departures=0,dispatched=0,arrived=0,in_transit=0,arrivals=0}
    flights[#flights+1]={from=a,to=b,info=info,contract=r,next=1,ready={},first=1,last=0}
  end
end

local function collect(t)
  for _,inv in ipairs(t.ports) do
    local room=t.room-t.stock
    if room<=0 then break end
    local n=inv.remove{name=t.item,count=room}
    t.stock=t.stock+n
    t.withdrawn=t.withdrawn+n
  end
end

local function deliver(t)
  if t.stock<=0 then return end
  for _=1,#t.ports do
    local inv=t.ports[t.index]
    t.index=t.index%#t.ports+1
    local n=inv.insert{name=t.item,count=math.min(t.stock,prototypes.item[t.item].stack_size)}
    t.stock=t.stock-n
    t.inserted=t.inserted+n
    if t.stock==0 then return end
  end
end

function M.tick(tick)
  for _,t in pairs(origins) do collect(t) end
  for _,f in ipairs(flights) do
    local a,b,info,c=f.from,f.to,f.info,f.contract
    -- A full load can leave as soon as it exists. Subsequent departures
    -- respect the fractional tick period without cumulative rounding drift.
    if a.stock>=c.batch and tick>=f.next and info.in_transit<info.flight_limit*c.batch then
      a.stock=a.stock-c.batch
      info.dispatched=info.dispatched+c.batch
      info.departures=info.departures+1
      info.first_departure=info.first_departure or tick
      f.next=(tick>math.ceil(f.next) and tick or f.next)+c.period
      f.last=f.last+1
      f.ready[f.last]=tick+c.delay
    end
    while f.first<=f.last and tick>=f.ready[f.first] and b.stock+c.batch<=b.room do
      info.arrived=info.arrived+c.batch
      info.arrivals=info.arrivals+1
      info.first_arrival=info.first_arrival or tick
      b.stock=b.stock+c.batch
      f.ready[f.first]=nil
      f.first=f.first+1
    end
    info.in_transit=info.dispatched-info.arrived
  end
  for _,t in pairs(receivers) do deliver(t) end
end

function M.snapshot()
  local out={sources={},destinations={},shipments={}}
  for name,t in pairs(origins) do
    out.sources[name]={withdrawn=t.withdrawn,waiting=t.stock,produced=t.stats.get_input_count{name=t.item}}
  end
  for name,t in pairs(receivers) do
    local stored=0
    for _,inv in ipairs(t.ports) do stored=stored+inv.get_item_count(t.item) end
    out.destinations[name]={inserted=t.inserted,waiting=t.stock,stored=stored,used=t.stats.get_output_count{name=t.item}}
  end
  for _,f in ipairs(flights) do
    local row={}
    for k,v in pairs(f.info) do row[k]=v end
    out.shipments[#out.shipments+1]=row
  end
  return out
end

return M
