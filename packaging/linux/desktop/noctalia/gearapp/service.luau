--!nonstrict
-- Follows `gearapp --status --watch` and publishes each line as "status". One for all bars.

local app = "'" .. string.gsub(noctalia.pluginDir() .. "/../../../gearapp", "'", "'\\''") .. "'"

local function publish(line)
  local status = noctalia.json.decode(line)
  if type(status) == "table" then
    noctalia.state.set("status", status)
  end
end

-- It ends when GearApp was updated, and the new one takes over. With 1 it ends because nobody reads it any more.
noctalia.runStream(`while :; do {app} --status --watch; [ $? -eq 1 ] && exit; sleep 2; done`, publish)

-- The widget asks for another DPI level: "next" or "prev". The new one shows at once.
noctalia.state.watch("dpi", function(word)
  if word ~= "next" and word ~= "prev" then
    return
  end
  noctalia.state.set("dpi", nil)
  noctalia.runAsync(`{app} --dpi {word} && {app} --status`, function(result)
    if result.exitCode == 0 then
      publish(result.stdout)
    end
  end)
end)

noctalia.state.watch("open", function(value)
  if value then
    noctalia.state.set("open", nil)
    noctalia.runAsync(app)
  end
end)
