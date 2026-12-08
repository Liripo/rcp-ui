local function load_action(launch, system)
  local action
  local effects = { opens = {}, writes = {} }
  local env = setmetatable({
    require = function(name)
      assert(name == "rcp_ui_launch")
      return launch
    end,
    rex = {
      action = function(value) action = value end,
      bind = function(key, name)
        assert(key == "ctrl+shift+j" and name == "rcp_ui")
      end,
      exec = function(argv)
        effects.opens[#effects.opens + 1] = argv
        return { ok = true }
      end,
    },
    io = { open = function(path, mode)
      assert(path == launch.inbox .. "/pending.tmp" and mode == "wb")
      return {
        write = function(_, value) effects.writes[#effects.writes + 1] = value; return true end,
        close = function() return true end,
      }
    end },
    os = {
      getenv = function() return system end,
      remove = function(path) assert(path == launch.inbox .. "/pending"); return true end,
      rename = function(from, to)
        assert(from == launch.inbox .. "/pending.tmp" and to == launch.inbox .. "/pending")
        return true
      end,
    },
  }, { __index = _G })
  setfenv(assert(loadfile("integration/rcp_ui.lua")), env)()
  return assert(action), effects
end

for _, launch in ipairs({ {}, { inbox = "test-inbox" } }) do
  for _, system in ipairs({ "Windows_NT", "Darwin" }) do
    local action, effects = load_action(launch, system)
    local function expect_local_hint(ctx)
      local ok, message = pcall(action.run, ctx)
      assert(not ok and tostring(message):find("RCP UI 仅支持远端终端，请先通过 Remote Hosts 连接主机。", 1, true),
        "local terminal did not show the remote-host hint")
    end
    expect_local_hint({ session_id = "session:one", block_id = "block:two" })
    expect_local_hint({ server = "", session_id = "session:one", block_id = "block:two" })
    assert(#effects.opens == 0 and #effects.writes == 0, "local terminal unexpectedly launched RCP UI")
    expect_local_hint({})
    action.run({ server = "cpu", session_id = "session:one", block_id = "block:two" })
    local expected = "rcp-ui://browse?server=cpu&session=session%3Aone&block=block%3Atwo"
    if launch.inbox then
      assert(#effects.opens == 0 and effects.writes[1] == expected, "remote development launch failed")
    else
      assert(#effects.opens == 1 and #effects.writes == 0, "remote installed launch failed")
      local argv = effects.opens[1]
      assert(argv[#argv] == expected, "remote terminal context was lost")
      assert(argv[1] == (system == "Windows_NT" and "rundll32.exe" or "/usr/bin/open"))
    end
  end
end
