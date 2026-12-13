local cfg=helpers.json_to_table(require("cases"))

script.on_event(defines.events.on_tick,function(event)
  if event.tick~=1 then return end
  local inv=game.create_inventory(1)
  local book=inv[1]
  book.set_stack{name="blueprint-book"}
  assert(book.import_stack(cfg.text)==0,"book import failed")
  assert(book.is_blueprint_book,"not a book")
  local slots=book.get_inventory(defines.inventory.item_main)
  local n=0
  for i=1,#slots do
    local bp=slots[i]
    if bp.valid_for_read then
      n=n+1
      local entry=assert(cfg.entries[i])
      assert(bp.is_blueprint and bp.label==entry.label,"blueprint index or label mismatch")
      local counts={}
      for _,e in pairs(bp.get_blueprint_entities()) do
        counts[e.name]=(counts[e.name] or 0)+1
      end
      for key,value in pairs(entry.counts) do
        assert(counts[key]==value,"inventory mismatch for "..key)
        counts[key]=nil
      end
      assert(not next(counts),"unexpected blueprint entity")
    end
  end
  inv.destroy()
  helpers.write_file("results.json",helpers.table_to_json({entries=n,version=script.active_mods}),false)
end)
