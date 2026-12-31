--!nonstrict
-- The battery of each device. A click opens GearApp, scrolling changes the DPI level of the mouse.
-- Hidden while GearApp does not run or finds no device.

local function color(device, low)
  if device.charging then
    return "primary"
  elseif not device.online then
    return "on_surface_variant"
  elseif device.battery and device.battery <= low then
    return "error"
  end
  return "on_surface"
end

local function render()
  local status = noctalia.state.get("status")
  local devices = status and status.running and status.devices or {}
  local parts, tips = {}, {}
  for _, device in devices do
    table.insert(tips, { device.name, device.detail })
    local texts = {}
    if device.battery then
      table.insert(texts, `{device.battery}%`)
    end
    -- A mouse on its cable has no battery to show, but its DPI.
    if device.dpi and (not device.battery or noctalia.getConfig("show_dpi")) then
      table.insert(texts, tostring(device.dpi))
    end
    -- Hidden in the settings of GearApp: only the tooltip has it.
    if #texts > 0 and not device.hidden then
      local paint = color(device, status.low)
      table.insert(parts, ui.glyph({ name = device.kind == "keyboard" and "keyboard" or "mouse", color = paint }))
      if not barWidget.isVertical() then
        table.insert(parts, ui.label({ text = table.concat(texts, " · "), color = paint, maxLines = 1 }))
      end
    end
  end
  barWidget.setVisible(#parts > 0)
  if #parts == 0 then
    return
  end
  barWidget.setTooltip(tips)
  local group = barWidget.isVertical() and ui.column or ui.row
  barWidget.render(group({ gap = 4, align = "center" }, parts))
end

noctalia.state.watch("status", render)

-- What is drawn while the bar is still being built gets lost.
noctalia.setUpdateInterval(2000)
function update()
  render()
end

function onClick()
  noctalia.state.set("open", true)
end

function onScroll(axis, steps, startsGesture)
  if axis == "vertical" and startsGesture then
    noctalia.state.set("dpi", steps < 0 and "next" or "prev")
  end
end

render()
