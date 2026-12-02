-- SPDX-FileCopyrightText: 2026 Maksym Motorny
-- SPDX-License-Identifier: BSD-3-Clause

-- The brains' Lua side (simulation/movement.rs;
-- docs/behavior/script-api-simulation-registry-and-game-graph.md, whose
-- section numbers these are): `brain:update()` (12.1) over the Rust side's
-- operations, so the simulation is not held while the smart terrains'
-- server objects answer (script API J 3.8, 5.9; offline-simulation.md 7.2,
-- 7.3). Run once per state, after the brain classes are registered.
--
-- Returns the entry function, which the Rust side keeps in the registry:
-- the brain update of an object by id, for the engine's scheduled update
-- (offline-simulation.md 7.1).

-- The Rust side's operations.
local raw = __volya_brain
__volya_brain = nil

-- The best suitability before a look asks any smart terrain
-- (offline-simulation.md 7.2): the most negative single-precision float.
local LEAST_SUITABILITY = -3.4028234663852886e38

-- 12.1. A smart zone's method is called as the object's member: a script
-- class's override or the engine's own.
local function update(id)
  -- 1: the smart-terrain choice (offline-simulation.md 7.2); a look gives
  -- the object's server object, then each smart terrain's id and server
  -- object. A more suitable one is taken at once; after the scan the one
  -- taken gets `register_npc`.
  local looked = {raw("look", id)}
  local npc = looked[1]
  if npc ~= nil then
    local best = LEAST_SUITABILITY
    for i = 2, #looked, 2 do
      local zone = looked[i + 1]
      if zone:enabled(npc) then
        best = raw("take", id, looked[i], zone:suitable(npc), best)
      end
    end
    local object, zone = raw("joined", id)
    if zone ~= nil then
      zone:register_npc(object)
      raw("looked", id)
    end
  end
  -- 2, 3: without a smart terrain path type 3; with one, its task.
  local object, zone = raw("terrain", id)
  if zone == nil then
    raw("move", id, false)
  else
    raw("move", id, true, zone:task(object))
  end
end

local brain = function(self) update(raw("id", self)) end
rawget(_G, "CALifeMonsterBrain").update = brain
rawget(_G, "CALifeHumanBrain").update = brain

return function(id) update(id) end
