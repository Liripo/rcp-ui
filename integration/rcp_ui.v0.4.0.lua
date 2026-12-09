-- Loaded by the local Rex desktop configuration.
local launch = require("rcp_ui_launch")
local function encode(s)
  return (s:gsub("([^%w%.%-%_~])", function(c)
    return string.format("%%%02X", string.byte(c))
  end))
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
    if launch.inbox then
      local pending = launch.inbox .. "/pending"
      local staging = pending .. ".tmp"
      local file = assert(io.open(staging, "wb"), "开发窗口已退出，请在新的 RCP UI 窗口重新启用快捷键")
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
