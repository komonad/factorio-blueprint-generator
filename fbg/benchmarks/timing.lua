local cfg=helpers.json_to_table(require("cases"))
local units={}
local surface
local function build(name,x,y,d,q)
  return assert(surface.create_entity{name=name,position={x,y},direction=d or 0,quality=q or "normal",
      force="player",raise_built=true,create_build_effect_smoke=false},name)
end
local function machine(x,y,recipe,n)
  local m=build("assembling-machine-3",x,y,0,"legendary")
  m.set_recipe(recipe)
  if n>0 then
    assert(m.get_module_inventory().insert{name="speed-module-3",count=n,quality="legendary"}==n)
  end
  return m
end
local function feed(x,y,name)
  local c=build("infinity-chest",x,y)
  c.set_infinity_container_filter(1,{name=name,count=500,mode="exactly"})
end
local function arm(x,y,d,kind)
  return build(kind or "bulk-inserter",x,y,d or 12,"legendary")
end
local function pair(x,y)
  local dx=cfg.belt and 6 or 4
  build("substation",x+1.5,y+3.5,0,"legendary")
  build("ee-infinity-accumulator-primary-output",x+3.5,y+3.5)
  local src=machine(x,y,"copper-cable",cfg.high and 3 or 1)
  local dst=machine(x+dx,y,"electronic-circuit",cfg.high and 1 or 0)
  feed(x-3,y,"copper-plate")
  arm(x-2,y)
  feed(x+dx,y-3,"iron-plate")
  arm(x+dx,y-2,0)
  arm(x+dx+2,y)
  build("infinity-chest",x+dx+3,y).remove_unfiltered_items=true
  if cfg.belt then
    for i=-1,1 do build("turbo-transport-belt",x+3,y+i,8) end
    arm(x+2,y-1,12,cfg.kind)
    arm(x+4,y+1,12,cfg.pick)
  else
    for i=1,cfg.count do arm(x+2,y+i-1,12,cfg.kind) end
  end
  units[#units+1]={src=src,dst=dst}
end
local function setup()
  game.forces.player.research_all_technologies()
  game.map_settings.pollution.enabled=false
  surface=game.create_surface("fixtures",{default_enable_all_autoplace_controls=false,
      autoplace_settings={entity={treat_missing_as_default=false}}})
  surface.request_to_generate_chunks({0,0},math.ceil(cfg.side/4)+1)
  surface.force_generate_chunk_requests()
end

script.on_event(defines.events.on_tick,function(e)
  if e.tick==1 then setup() end
  if e.tick>1 and e.tick<=61 then
    for i=e.tick-2,cfg.side*cfg.side-1,60 do
      local col,row=i%cfg.side+1,math.floor(i/cfg.side)+1
      pair((col-cfg.side/2)*16-7.5,(row-cfg.side/2)*12-5.5)
    end
  elseif e.tick==cfg.start then
    for _,p in ipairs(units) do
      p.before=p.dst.products_finished
    end
  elseif e.tick==cfg.start+cfg.ticks+1 then
    local n,lo,hi=0,math.huge,0
    for _,p in ipairs(units) do
      local v=p.dst.products_finished-p.before
      n=n+v
      lo=math.min(lo,v)
      hi=math.max(hi,v)
    end
    local scale=60/(cfg.ticks+1)
    helpers.write_file("throughput.json",helpers.table_to_json({
      mean=n*scale/#units,minimum=lo*scale,maximum=hi*scale,
      capacity=units[1].dst.crafting_speed/units[1].dst.get_recipe().energy,units=#units,
      versions=script.active_mods}),false)
  end
end)
