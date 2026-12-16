-- Each feeder loads iron on its left and copper on its right. The counters
-- identify both the incoming lane and the destination lane after the turn.
local rows, runs = {}, {}
local names = {"iron-plate","copper-plate"}
local warmup, stop = 1200, 4800

local function build(surface,x,y,prefix,source,direction,kind)
  local function place(name,col,row,d,t)
    return assert(surface.create_entity{name=prefix..name,position={x+col+.5,y+row+.5},
      direction=d,type=t,force="player",create_build_effect_smoke=false})
  end
  local function belt(col,row,d) return place("transport-belt",col,row,d) end
  local row = {prefix=prefix,source=source,direction=direction,kind=kind,
    a={0,0,0,0},b={0,0,0,0},feed={0,0}}
  local run = {row=row,feeder=belt(-6,0,4),sinks={}}
  rows[#rows+1] = row
  runs[#runs+1] = run
  for i=-5,-2 do belt(i,0,4) end
  if source=="belt" then belt(-1,0,4) else place("splitter",-1,.5,4) end
  local function outlet(start,d,key)
    local dy = d==0 and -1 or 1
    local mouth = place("underground-belt",0,start,d,kind)
    local exit = start
    if kind=="input" then
      exit = start+3*dy
      place("underground-belt",0,exit,d,"output")
    else
      place("underground-belt",0,start-3*dy,d,"input")
    end
    assert(mouth.belt_to_ground_type==kind)
    belt(0,exit+dy,d)
    run.sinks[key] = belt(0,exit+2*dy,d)
  end
  outlet(0,direction,"a")
  if source=="double" then outlet(1,8,"b") end
end

script.on_event(defines.events.on_tick,function(t)
  if t.tick==1 then
    local surface = game.surfaces[1]
    surface.request_to_generate_chunks({0,0},5)
    surface.force_generate_chunk_requests()
    for _,e in pairs(surface.find_entities({{-125,-125},{125,125}})) do
      if e.valid and e.type~="character" then e.destroy() end
    end
    for i,prefix in ipairs({"","fast-","express-","turbo-"}) do
      local x,y = i*28-79,-75
      for _,kind in ipairs({"input","output"}) do
        for _,d in ipairs({0,8}) do
          for _,source in ipairs({"belt","splitter"}) do
            build(surface,x,y,prefix,source,d,kind)
            y = y+13
          end
        end
      end
      build(surface,x,y,prefix,"double",0,"input")
    end
  end
  for _,r in ipairs(runs) do
    for l,name in ipairs(names) do
      if r.feeder.get_transport_line(l).insert_at_back{name=name,count=1} and t.tick>warmup then
        r.row.feed[l] = r.row.feed[l]+1
      end
    end
    for k,belt in pairs(r.sinks) do
      for lane=1,2 do
        local line = belt.get_transport_line(lane)
        for i,name in ipairs(names) do
          local n = line.remove_item{name=name,count=100}
          if t.tick>warmup then
            local j = (lane-1)*2+i
            r.row[k][j] = r.row[k][j]+n
          end
        end
      end
    end
  end
  if t.tick==stop then helpers.write_file("results.json",helpers.table_to_json(rows),false) end
end)
