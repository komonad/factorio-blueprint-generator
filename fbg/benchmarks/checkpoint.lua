-- A snapshot holds only references to metered outlets and their identities.
-- Rebuild the transport lines on load because they belong to the loaded surface.
local resumed=false
local ready=false
local continuous_tick=array_tick
script.on_load(function()
  resumed=storage.meters~=nil
end)

local function save_meters(tick)
  storage.meters={}
  storage.stage=tick
  for i,c in ipairs(contexts) do
    local m={x=c.dx,y=c.dy,errors=c.errors,revived=c.revived,modules=c.modules,sinks={},
             environment=c.environment,properties=c.properties}
    for _,s in ipairs(c.sinks) do
      local port={name=s.name,target=s.target,belt=s.belt}
      if s.fluid then
        port.drain=s.e
        port.producers={}
        for _,producer in ipairs(s.producers) do
          port.producers[#port.producers+1]={e=producer.ref.e,product=producer.product}
        end
      end
      m.sinks[#m.sinks+1]=port
    end
    storage.meters[i]=m
  end
  game.speed=1
  game.server_save("ready")
end

local function restore_meters(tick)
  assert(#storage.meters==cfg.array.cols*cfg.array.rows)
  for i,m in ipairs(storage.meters) do
    local c={dx=m.x,dy=m.y,errors=m.errors,seen={},revived=m.revived,modules=m.modules,sinks={},
             environment=m.environment,properties=m.properties}
    for _,s in ipairs(m.sinks) do
      local port={name=s.name,target=s.target,total=0,second=0,series={},misses=0,peak=0}
      if s.drain then
        assert(s.drain.valid)
        port.e,port.fluid,port.previous=s.drain,s.name,0
        port.inventory,port.lanes,port.lane_short,port.producers={},{},{},{}
        for _,producer in ipairs(s.producers) do
          assert(producer.e.valid)
          port.producers[#port.producers+1]={
            ref={e=producer.e},recipe=producer.e.get_recipe(),product=producer.product}
        end
      else
        local belt=s.belt
        assert(belt.valid)
        port.lines={belt.get_transport_line(1),belt.get_transport_line(2)}
        port.last,port.lanes,port.lane_short,port.lane_now={},{0,0},{0,0},{0,0}
      end
      c.sinks[#c.sinks+1]=port
    end
    contexts[i]=c
  end
  helpers.write_file("resume.json",helpers.table_to_json({stage=storage.stage,first=tick,version=script.active_mods}),false)
  ready=true
end

array_tick=function(tick)
  if resumed then
    if not ready then restore_meters(tick) end
    if cfg.timing_only then return end
    return continuous_tick(tick)
  end
  if tick==1 then
    assert(game.is_multiplayer())
    game.speed=128
  end
  -- The engine completes a save after the requesting tick. Leave a full second
  -- to reconstruct and prime stack identities before the first measured second.
  if tick==60*(cfg.warmup-1) then save_meters(tick) end
  if tick==60*(cfg.warmup-1)+1 then
    helpers.write_file("checkpoint.txt",tostring(storage.stage),false)
    game.tick_paused=true
  end
end
