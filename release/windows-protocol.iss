[Setup]
ChangesAssociations=yes

[Registry]
Root: HKCU; Subkey: "Software\Classes\rcp-ui"; ValueType: string; ValueName: ""; ValueData: "URL:RCP UI"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\rcp-ui"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\rcp-ui\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\RCP UI.exe"",0"
Root: HKCU; Subkey: "Software\Classes\rcp-ui\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\RCP UI.exe"" ""%1"""
