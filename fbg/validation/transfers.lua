-- Material exchange between isolated plots. The sender supplies real items and
-- the receiving loader has no infinity filters from the first simulation tick.
local M={}
local origins,receivers,flights={},{},{}

local function terminal(groups,case,key,exporting)
  local tag=case.spec.id.."/"..key
  if groups[tag] then return groups[tag] end
  local t={ports={},stats=case.stats,item=key,index=1,withdrawn=0,stock=0,room=0,inserted=0,expired=0}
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
    a.lifetime,b.lifetime=r.lifetime,r.lifetime
    a.room=a.room+r.batch*2
    b.room=b.room+r.batch*2
    -- Reserve room for the normal pipeline and one load waiting to unload.
    local limit=1+math.ceil(r.delay/r.period)
    local info={flight_limit=limit,item=r.item,origin=r.origin,destination=r.destination,batch=r.batch,
                departures=0,dispatched=0,arrived=0,rejected=0,in_transit=0,arrivals=0}
    flights[#flights+1]={from=a,to=b,info=info,contract=r,next=1,ready={},first=1,last=0}
  end
end

-- Only perishable cargo needs a FIFO. Each lot keeps its original absolute
-- expiry across collection, dispatch, flight and unloading.
local function deposit(q,n,expiry)
  q.stock=q.stock+n
  if not expiry or n==0 then return end
  if q.tail and q.tail.expiry==expiry then
    q.tail.count=q.tail.count+n
  else
    local lot={count=n,expiry=expiry}
    if q.tail then q.tail.next=lot else q.head=lot end
    q.tail=lot
  end
  if q.ready then q.earliest=math.min(q.earliest or expiry,expiry) end
end

local function withdraw(q,n,destination)
  assert(n<=q.stock)
  q.stock=q.stock-n
  if not q.head then
    if destination then deposit(destination,n) end
    return
  end
  while n>0 do
    local lot=q.head
    local take=math.min(n,lot.count)
    if destination then deposit(destination,take,lot.expiry) end
    n=n-take
    lot.count=lot.count-take
    if lot.count==0 then
      q.head=lot.next
      if not q.head then q.tail=nil end
    end
  end
end

local function expire(q,tick)
  while q.head and q.head.expiry<=tick do
    q.expired=q.expired+q.head.count
    withdraw(q,q.head.count)
  end
end

local function collect(t,tick)
  expire(t,tick)
  for _,inv in ipairs(t.ports) do
    local room=t.room-t.stock
    if room<=0 then break end
    if not t.lifetime then
      local n=inv.remove{name=t.item,count=room}
      deposit(t,n)
      t.withdrawn=t.withdrawn+n
    else
      while room>0 do
        local stack=inv.find_item_stack(t.item)
        if not stack then break end
        local n=math.min(room,stack.count)
        assert(stack.spoil_tick>0,"missing cargo expiry")
        deposit(t,n,stack.spoil_tick)
        if n==stack.count then stack.clear() else stack.count=stack.count-n end
        room=room-n
        t.withdrawn=t.withdrawn+n
      end
    end
  end
end

local function deliver(t,tick)
  if t.stock<=0 then return end
  for _=1,#t.ports do
    local inv=t.ports[t.index]
    t.index=t.index%#t.ports+1
    local room=prototypes.item[t.item].stack_size
    while room>0 and t.stock>0 do
      expire(t,tick)
      if t.stock==0 then return end
      local stack={name=t.item,count=math.min(room,t.stock)}
      if t.lifetime then
        stack.count=math.min(stack.count,t.head.count)
        stack.spoil_percent=math.max(0,1-(t.head.expiry-tick)/t.lifetime)
      end
      local n=inv.insert(stack)
      if n==0 then break end
      withdraw(t,n)
      t.inserted=t.inserted+n
      room=room-n
    end
    if t.stock==0 then return end
  end
end

local function land(f,tick)
  local b,info,c=f.to,f.info,f.contract
  while f.first<=f.last do
    local load=f.ready[f.first]
    if tick<load.ready then break end
    if load.earliest and load.earliest<=tick then
      -- Contracts require intact batches. Quarantine the entire rejected load.
      info.rejected=info.rejected+c.batch
    elseif b.stock+c.batch<=b.room then
      if load.earliest then
        local left=load.earliest-tick
        info.minimum_remaining=math.min(info.minimum_remaining or left,left)
      end
      info.arrived=info.arrived+c.batch
      info.arrivals=info.arrivals+1
      info.first_arrival=info.first_arrival or tick
      withdraw(load,c.batch,b)
    else
      break
    end
    f.ready[f.first]=nil
    f.first=f.first+1
  end
  info.in_transit=info.dispatched-info.arrived-info.rejected
end

function M.tick(tick)
  for _,t in pairs(origins) do collect(t,tick) end
  for _,f in ipairs(flights) do
    local a,info,c=f.from,f.info,f.contract
    -- A full load can leave as soon as it exists. Subsequent departures
    -- respect the fractional tick period without cumulative rounding drift.
    if a.stock>=c.batch and tick>=f.next and info.in_transit<info.flight_limit*c.batch then
      info.dispatched=info.dispatched+c.batch
      info.departures=info.departures+1
      info.first_departure=info.first_departure or tick
      f.next=(tick>math.ceil(f.next) and tick or f.next)+c.period
      f.last=f.last+1
      local load={ready=tick+c.delay,stock=0}
      withdraw(a,c.batch,load)
      f.ready[f.last]=load
    end
    land(f,tick)
  end
  for _,t in pairs(receivers) do deliver(t,tick) end
end

function M.snapshot()
  local out={sources={},destinations={},shipments={}}
  for name,t in pairs(origins) do
    out.sources[name]={withdrawn=t.withdrawn,waiting=t.stock,expired=t.expired,produced=t.stats.get_input_count{name=t.item}}
  end
  for name,t in pairs(receivers) do
    local stored=0
    for _,inv in ipairs(t.ports) do stored=stored+inv.get_item_count(t.item) end
    out.destinations[name]={inserted=t.inserted,waiting=t.stock,expired=t.expired,stored=stored,
                            produced=t.stats.get_input_count{name=t.item},used=t.stats.get_output_count{name=t.item}}
  end
  for _,f in ipairs(flights) do
    local row={}
    for k,v in pairs(f.info) do row[k]=v end
    out.shipments[#out.shipments+1]=row
  end
  return out
end

return M
