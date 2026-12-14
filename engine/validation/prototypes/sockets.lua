local cfg=helpers.json_to_table(require("cases"))
script.on_event(defines.events.on_tick,function(e)
  if e.tick~=1 then return end
  local f=game.forces.player
  f.research_all_technologies()
  local surface=game.create_surface("ports",{default_enable_all_autoplace_controls=false,
    autoplace_settings={entity={treat_missing_as_default=false}}})
  surface.request_to_generate_chunks({0,0},2)
  surface.force_generate_chunk_requests()
  local sockets={}
  for _,task in ipairs(cfg) do
    for name,value in pairs(task.properties) do surface.set_property(name,value) end
    local m=assert(surface.create_entity{name=task.name,position={0,0},recipe=task.recipe,force=f})
    assert(m.get_recipe() and m.get_recipe().name==task.recipe,task.name.." cannot bind "..task.recipe)
    local groups={}
    for j=1,m.fluids_count do
      local pos={}
      for _,v in ipairs(m.get_fluid_box_pipe_connections(j) or {}) do
        pos[#pos+1]={v.position.x-m.position.x,v.position.y-m.position.y,
                     v.target_position.x-v.position.x,v.target_position.y-v.position.y}
      end
      groups[j]=pos
    end
    sockets[#sockets+1]=groups
    m.destroy()
  end
  -- The engine computes missing prototype weights from ingredients and stack sizes.
  local cargo={}
  for name,p in pairs(prototypes.item) do
    if p.weight>0 then cargo[name]={weight=p.weight,stack=p.stack_size} end
  end
  helpers.write_file("results.json",helpers.table_to_json{sockets=sockets,cargo=cargo},false)
end)
