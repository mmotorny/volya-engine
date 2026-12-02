-- SPDX-FileCopyrightText: 2026 Maksym Motorny
-- SPDX-License-Identifier: BSD-3-Clause

-- Script windows' Lua side (script_windows.rs;
-- docs/behavior/script-api-script-windows-base-events-and-keys.md, whose
-- section numbers these are): each script window's callback list and the
-- member `AddCallback` (5.3), set on the class `CUIScriptWnd`. Run once per
-- state, after the class is registered.
--
-- Returns the entry function, which the Rust side keeps in the registry.
-- Callbacks are called protected; a failure returns ("error", text) for the
-- Rust side to stop the game with.

-- The Rust side: a script window's id and an event kept as its low 16
-- bits, raising for anything else.
local window_of = __volya_script_window_of
__volya_script_window_of = nil

local pcall, rawequal, select, tostring, type, error =
  pcall, rawequal, select, tostring, type, error

local CUIScriptWnd = rawget(_G, "CUIScriptWnd")

-- A raised value as text, raising nothing.
local function describe(raised)
  local ok, text = pcall(tostring, raised)
  if ok and type(text) == "string" then return text end
  return "(error object is a " .. type(raised) .. " value)"
end

-- Script window id -> its entries, in the order added: {name, event, f,
-- object, with_object}. Entries are never replaced or removed.
local lists = {}

-- `AddCallback(name, event, f)` and `AddCallback(name, event, f, object)`:
-- a text, a number, a function or nil, any value. A nil `f` makes an entry
-- that holds no function.
local function add_callback(self, ...)
  local n = select("#", ...)
  local name, event, f, object = ...
  if (n ~= 3 and n ~= 4) or type(name) ~= "string" or type(event) ~= "number"
      or (f ~= nil and type(f) ~= "function") then
    error("CUIScriptWnd:AddCallback: no form of it takes these arguments", 2)
  end
  local id, kept = window_of(self, event)
  local list = lists[id]
  if list == nil then
    list = {}
    lists[id] = list
  end
  list[#list + 1] = {name = name, event = kept, f = f, object = object, with_object = n == 4}
end

-- Script window `id` receives a message from a sender named `name` (nil
-- for none) with `event`: the first entry for both is called ("called"),
-- or there is none ("none"); an entry without a function calls nothing.
-- Names are texts compared as they are, the empty one included: a sender
-- without a name matches no entry, and `""` only a sender named `""`.
local function message(id, name, event)
  local list = lists[id]
  if list == nil then return "none" end
  for i = 1, #list do
    local e = list[i]
    if rawequal(e.name, name) and e.event == event then
      if e.f == nil then return "called" end
      local ok, raised
      if e.with_object then
        ok, raised = pcall(e.f, e.object)
      else
        ok, raised = pcall(e.f)
      end
      if not ok then return "error", describe(raised) end
      return "called"
    end
  end
  return "none"
end

-- Script objects of script windows that `AttachChild` took away from the
-- scripts: each window keeps a reference to its own (3.1).
local kept = {}

CUIScriptWnd.AddCallback = add_callback

return function(op, ...)
  if op == "message" then
    return message(...)
  elseif op == "keep" then
    kept[#kept + 1] = ...
  end
end
