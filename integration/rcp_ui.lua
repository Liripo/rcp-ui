-- Loaded by the local Rex desktop configuration.
local launch = require("rcp_ui_launch")
local function encode(s)
  return (s:gsub("([^%w%.%-%_~])", function(c)
    return string.format("%%%02X", string.byte(c))
  end))
end

local function read(path)
  local file = io.open(path, "rb")
  if not file then return nil end
  local contents = file:read("*a")
  file:close()
  return contents
end

local function active_inbox(root)
  local name = read(root .. "/active")
  if not name or not name:match("^%d+%-%d+$") then return nil end
  local inbox = root .. "/" .. name
  local heartbeat = tonumber(read(inbox .. "/ready"))
  -- Rust refreshes the heartbeat every two seconds while the dev window runs.
  if heartbeat and math.abs(os.time() - heartbeat) <= 6 then return inbox end
end

rex.action{
  name = "rcp_ui",
  title = "RCP UI · 打开文件面板",
  run = function(ctx)
    if not ctx.server or ctx.server == "" then
      error("RCP UI 仅支持远端终端，请先通过 Remote Hosts 连接主机。", 0)
    end
    assert(ctx.session_id and ctx.block_id, "请先选择 Rex 终端面板")
    local url = "rcp-ui://browse?server=" .. encode(ctx.server or "")
      .. "&session=" .. encode(ctx.session_id) .. "&block=" .. encode(ctx.block_id)
    if launch.inbox_root or launch.inbox then
      local unavailable = "开发窗口未运行，请先启动 nsh run"
      local inbox = launch.inbox_root and active_inbox(launch.inbox_root) or launch.inbox
      assert(inbox, unavailable)
      local pending = inbox .. "/pending"
      local staging = pending .. ".tmp"
      local file = assert(io.open(staging, "wb"), unavailable)
      assert(file:write(url))
      assert(file:close())
      os.remove(pending)
      assert(os.rename(staging, pending))
      return
    end
    local argv
    if os.getenv("OS") == "Windows_NT" then
      argv = {"rundll32.exe", "url.dll,FileProtocolHandler", url}
    else
      argv = {"/usr/bin/open", url}
    end
    local result, err = rex.exec(argv)
    assert(result and result.ok, err or (result and result.stderr))
  end,
}
rex.bind(launch.shortcut or "ctrl+shift+j", "rcp_ui")
