local function load_action(launch, system, heartbeat)
  local action
  local effects = { opens = {}, writes = {} }
  local inbox = launch.inbox or (launch.inbox_root and launch.inbox_root .. "/8790-1")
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
      if mode == "rb" then
        local contents
        if path == launch.inbox_root .. "/active" then
          contents = "8790-1"
        else
          assert(path == inbox .. "/ready")
          contents = heartbeat
        end
        return { read = function() return contents end, close = function() return true end }
      end
      assert(path == inbox .. "/pending.tmp" and mode == "wb")
      return {
        write = function(_, value) effects.writes[#effects.writes + 1] = value; return true end,
        close = function() return true end,
      }
    end },
    os = {
      getenv = function() return system end,
      time = function() return 100 end,
      remove = function(path) assert(path == inbox .. "/pending"); return true end,
      rename = function(from, to)
        assert(from == inbox .. "/pending.tmp" and to == inbox .. "/pending")
        return true
      end,
    },
  }, { __index = _G })
  setfenv(assert(loadfile("integration/rcp_ui.lua")), env)()
  return assert(action), effects
end

for _, launch in ipairs({ {}, { inbox = "test-inbox" }, { inbox_root = "test-project" } }) do
  for _, system in ipairs({ "Windows_NT", "Darwin" }) do
    local action, effects = load_action(launch, system, "99")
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
    if launch.inbox or launch.inbox_root then
      assert(#effects.opens == 0 and effects.writes[1] == expected, "remote development launch failed")
    else
      assert(#effects.opens == 1 and #effects.writes == 0, "remote installed launch failed")
      local argv = effects.opens[1]
      assert(argv[#argv] == expected, "remote terminal context was lost")
      assert(argv[1] == (system == "Windows_NT" and "rundll32.exe" or "/usr/bin/open"))
    end
  end
end

local stale, effects = load_action({ inbox_root = "test-project" }, "Darwin", "90")
local ok, message = pcall(stale.run, { server = "cpu", session_id = "one", block_id = "two" })
assert(not ok and tostring(message):find("开发窗口未运行", 1, true), "stale development inbox did not report an error")
assert(#effects.opens == 0 and #effects.writes == 0, "stale development inbox unexpectedly launched RCP UI")
