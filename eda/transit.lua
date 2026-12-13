local cfg=helpers.json_to_table(require("cases"))
local probes={}

local function setup()
  local force=game.forces.player
  force.research_all_technologies()
  game.map_settings.pollution.enabled=false
  assert(force.belt_stack_size_bonus==3)
  local surface=game.create_surface("transport",{
    default_enable_all_autoplace_controls=false,
    autoplace_settings={entity={treat_missing_as_default=false}}})
  surface.request_to_generate_chunks({0,0},math.ceil(math.max(cfg.width,cfg.height)/64)+2)
  surface.force_generate_chunk_requests()
  local inv=game.create_inventory(1)
  inv[1].set_stack{name="blueprint"}
  assert(inv[1].import_stack(cfg.text)==0)
  inv[1].build_blueprint{surface=surface,force=force,position={0,0},build_mode=defines.build_mode.forced}
  local n=0
  for _,g in pairs(surface.find_entities_filtered{type="entity-ghost"}) do
    if g.valid then
      local _,e=g.revive{raise_revive=true}
      assert(e)
      n=n+1
    end
  end
  inv.destroy()
  assert(n==cfg.entities,n.."/"..cfg.entities)
  for _,e in pairs(surface.find_entities_filtered{name="ee-infinity-loader"}) do
    if e.loader_type=="input" then
      local belt=assert(surface.find_entity("turbo-transport-belt",{e.position.x-1,e.position.y}))
      local a,b=belt.get_transport_line(1),belt.get_transport_line(2)
      assert(a.line_length==1 and b.line_length==1)
      probes[#probes+1]={lines={a,b},prior={},count={0,0}}
    end
  end
  assert(#probes==cfg.outputs)
end

-- Stack identities are sampled after the timing window, including a baseline tick.
local function read(accumulate)
  for _,p in ipairs(probes) do
    local seen={}
    for side,line in ipairs(p.lines) do
      for _,v in ipairs(line.get_detailed_contents()) do
        if accumulate and not p.prior[v.unique_id] then
          p.count[side]=p.count[side]+v.stack.count
        end
        seen[v.unique_id]=true
      end
    end
    p.prior=seen
  end
end

script.on_event(defines.events.on_tick,function(e)
  if e.tick==1 then setup() end
  local t=e.tick-cfg.start-cfg.ticks
  if t<0 then return end
  read(t>0)
  if t==cfg.check then
    local totals={0,0}
    local low,high=math.huge,0
    for _,p in ipairs(probes) do
      local count=p.count[1]+p.count[2]
      low=math.min(low,count)
      high=math.max(high,count)
      for i=1,2 do totals[i]=totals[i]+p.count[i] end
    end
    local scale=60/cfg.check
    helpers.write_file("transport.json",helpers.table_to_json{
      mean=(totals[1]+totals[2])*scale/#probes,minimum=low*scale,maximum=high*scale,
      left=totals[1]*scale/#probes,right=totals[2]*scale/#probes,outputs=#probes,
      versions=script.active_mods},false)
  end
end)
