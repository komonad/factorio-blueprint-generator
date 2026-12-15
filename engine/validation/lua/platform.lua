  local external=spec.power.external
  if external then
    assert(surface.platform,"missing space platform")
    if c.counts[external.name] then fail(c,"power source inside blueprint") end
    local p=external.position
    c.external=assert(surface.create_entity{
      name=external.name,position={c.dx+p.x,c.dy+p.y},force=force
    },"missing external power source")
    c.environment.external_power={name=c.external.name,position=coord(c,c.external)}
  elseif c.counts["ee-infinity-accumulator-primary-output"]~=1 then
    fail(c,"power source count")
  end
