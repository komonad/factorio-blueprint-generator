-- Continuous collection runs independently of timed update windows.
local function capture_inventory(c)
  local report={}
  for _,m in ipairs(c.machines) do
    local e=m.e
    local recipe=e.get_recipe()
    if recipe and cfg.inventory[recipe.name] then
      local row=report[recipe.name] or {crafts=0,inputs={},states={},missing={}}
      report[recipe.name]=row
      row.crafts=row.crafts+e.products_finished
      local state=statuses[e.status] or "other"
      row.states[state]=(row.states[state] or 0)+1
      local inv=e.get_inventory(defines.inventory.crafter_input)
      if inv then
        for _,ingredient in pairs(recipe.ingredients) do
          if ingredient.type=="item" then
            local key=ingredient.name
            local count=inv.get_item_count(key)
            row.inputs[key]=(row.inputs[key] or 0)+count
            if count<ingredient.amount then row.missing[key]=(row.missing[key] or 0)+1 end
          end
        end
      end
    end
  end
  return report
end

local function snapshot(t)
  local out={second=t,production=counters(contexts[1]),stock={}}
  for _,i in ipairs(cfg.traces) do
    out.stock[tostring(i)]=capture_inventory(contexts[i])
  end
  helpers.write_file("trace.jsonl",helpers.table_to_json(out).."\n",true)
end

array_tick=function(tick)
  if tick<1 or tick<cfg.start*60 or tick>cfg.stop*60 then return end
  for _,c in ipairs(contexts) do
    measure(c,tick)
    if tick==cfg.start*60 then
      -- Prime belt identities and the fluid inventory at the window boundary.
      for _,sink in ipairs(c.sinks) do sink.series={} end
    end
  end
  if tick<=cfg.start*60 or tick%60~=0 then return end
  local second=tick/60
  if #cfg.traces>0 then snapshot(second) end
  if second%30==0 or second==cfg.stop then
    local chunk={second=second,plots={}}
    for i,c in ipairs(contexts) do
      local plot={errors=c.errors,environment=c.environment,properties=c.properties,entities=c.revived,modules=c.modules,outputs={},x=c.dx,y=c.dy}
      for _,sink in ipairs(c.sinks) do
        plot.outputs[#plot.outputs+1]={item=sink.name,target=sink.target,samples=sink.series}
        sink.series={}
      end
      chunk.plots[i]=plot
    end
    if second==cfg.stop then chunk.version=script.active_mods end
    helpers.write_file("continuous.jsonl",helpers.table_to_json(chunk).."\n",true)
  end
end
