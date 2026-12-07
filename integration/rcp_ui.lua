-- Loaded by the local Rex desktop configuration.
local function encode(s)
  return (s:gsub("([^%w%.%-%_~])", function(c)
    return string.format("%%%02X", string.byte(c))
  end))
end

rex.action{
  name = "rcp_ui",
  title = "RCP UI · 打开文件面板",
  run = function(ctx)
    assert(ctx.session_id and ctx.block_id, "请先选择 Rex 终端面板")
    local url = "rcp-ui://browse?server=" .. encode(ctx.server or "")
      .. "&session=" .. encode(ctx.session_id) .. "&block=" .. encode(ctx.block_id)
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
rex.bind("ctrl+shift+j", "rcp_ui")
